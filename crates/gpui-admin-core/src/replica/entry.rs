//! Pinned replica query-entry contract (`tech-spec/contracts/replica-entry.md`)
//! and full windowed query layer (GA-D002, ADR-005).
//!
//! This module defines and re-exports the five pinned entities under ADR-005:
//! - [`QueryKey`]: entry identity keyed by `(filter, sort, search)`.
//! - [`QueryEntry`]: windowed demand with `RangeSet` tracking, generation
//!   counters, task cancellation on invalidation, `total: Option<u64>`, cursor
//!   continuation, memoized joined views, and per-frame notification coalescing.
//! - [`RecordStore`]: immutable `Arc<R::Record>` store with per-record
//!   [`DriftError`] containment and read-time overlay support.
//! - Observer registration and post-install notification ([`ObserverId`],
//!   [`EntryObserver`]).
//! - [`DriftError`]: contained per-record fault that leaves sibling records
//!   usable.

use std::any::Any;
use std::collections::BTreeMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::provider::{
    FieldSet, FilterClause, FilterValue, GetListParams, OpaqueCursor, Query, Resource, SortDir,
    Window,
};

use super::range_set::RangeSet;
pub use super::store::{DriftError, InstallItem, RecordSlot, RecordStore};

/// Monotonic generation tag for a [`QueryEntry`] (ADR-005, resilience.md).
///
/// Every invalidation increments the generation and abandons in-flight fetches;
/// any late response carrying an older generation is discarded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Generation(u64);

impl Generation {
    /// Initial generation (`0`).
    pub const ZERO: Self = Self(0);

    /// Raw monotonic counter value.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }

    /// Returns the next generation in monotonic order.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

/// Outcome of attempting to install a window response into a [`QueryEntry`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallOutcome {
    /// Response matched the current generation and installed `count` rows.
    Installed {
        /// Number of rows installed.
        count: usize,
        /// Generation at which the install occurred.
        generation: Generation,
    },
    /// Response carried a stale generation and was discarded without modifying
    /// the record store or notifying observers.
    StaleDiscarded {
        /// Generation attached to the late fetch ticket.
        ticket_generation: Generation,
        /// Current active generation of the entry.
        current_generation: Generation,
    },
}

/// Memoized joined view of a [`QueryEntry`] over its [`RecordStore`].
///
/// Holds `Arc<R::Record>` handles (cheap pointer clones) and is rebuilt only
/// when a relevant change occurs on rows belonging to this entry.
pub struct MemoizedView<R: Resource> {
    generation: Generation,
    version: u64,
    rows: BTreeMap<usize, RecordSlot<R>>,
}

impl<R: Resource> MemoizedView<R> {
    /// Entry generation at which this view was built.
    #[must_use]
    pub const fn generation(&self) -> Generation {
        self.generation
    }

    /// Monotonic view version incremented on each rebuild or in-place patch.
    #[must_use]
    pub const fn version(&self) -> u64 {
        self.version
    }

    /// Number of visible rows in this memoized view.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the memoized view has no visible rows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Reads the memoized record slot at `row_index`.
    #[must_use]
    pub fn get(&self, row_index: usize) -> Option<&RecordSlot<R>> {
        self.rows.get(&row_index)
    }

    /// Iterates over `(row_index, slot)` pairs in ascending index order.
    pub fn iter(&self) -> impl Iterator<Item = (usize, &RecordSlot<R>)> {
        self.rows.iter().map(|(idx, slot)| (*idx, slot))
    }
}

impl<R: Resource> fmt::Debug for MemoizedView<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoizedView")
            .field("generation", &self.generation)
            .field("version", &self.version)
            .field("len", &self.rows.len())
            .finish()
    }
}

/// Identity of one query entry inside a Resource Replica: `(filter, sort, search)`.
///
/// A different `(filter, sort, search)` triple is a distinct entry. `None` and
/// `Some(term)` differ; two different search terms with the same filter and
/// sort are two distinct entries.
pub struct QueryKey<R: Resource> {
    filters: Vec<FilterClause<R>>,
    sort: Vec<(R::Field, SortDir)>,
    search: Option<String>,
}

impl<R: Resource> QueryKey<R> {
    /// Builds a key from its `(filter, sort, search)` components.
    #[must_use]
    pub fn new(
        filters: Vec<FilterClause<R>>,
        sort: Vec<(R::Field, SortDir)>,
        search: Option<String>,
    ) -> Self {
        Self {
            filters,
            sort,
            search,
        }
    }

    /// Extracts the pinned `(filter, sort, search)` key from a Provider [`Query`].
    #[must_use]
    pub fn from_query(query: &Query<R>) -> Self {
        Self {
            filters: query.filters.clone(),
            sort: query.sort.clone(),
            search: query.search.clone(),
        }
    }

    /// Reconstructs a Provider [`Query`] from this key.
    #[must_use]
    pub fn to_query(&self) -> Query<R> {
        Query {
            filters: self.filters.clone(),
            search: self.search.clone(),
            sort: self.sort.clone(),
            extension: None,
        }
    }

    /// The typed filter clauses.
    #[must_use]
    pub fn filters(&self) -> &[FilterClause<R>] {
        &self.filters
    }

    /// The typed sort keys.
    #[must_use]
    pub fn sort(&self) -> &[(R::Field, SortDir)] {
        &self.sort
    }

    /// The optional free-text search term, distinct from filters.
    #[must_use]
    pub fn search(&self) -> Option<&str> {
        self.search.as_deref()
    }

    /// Set of fields referenced by this key's filter clauses.
    #[must_use]
    pub fn filter_fields(&self) -> FieldSet<R::Field> {
        self.filters.iter().map(|c| c.field).collect()
    }

    /// Set of fields referenced by this key's sort clauses.
    #[must_use]
    pub fn sort_fields(&self) -> FieldSet<R::Field> {
        self.sort.iter().map(|(field, _)| *field).collect()
    }

    /// Union of filter and sort fields that affect membership or ordering.
    #[must_use]
    pub fn affected_fields(&self) -> FieldSet<R::Field> {
        self.filter_fields() | self.sort_fields()
    }
}

impl<R: Resource> Clone for QueryKey<R> {
    fn clone(&self) -> Self {
        Self {
            filters: self.filters.clone(),
            sort: self.sort.clone(),
            search: self.search.clone(),
        }
    }
}

impl<R: Resource> fmt::Debug for QueryKey<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueryKey")
            .field("filters", &self.filters)
            .field("sort", &self.sort)
            .field("search", &self.search)
            .finish()
    }
}

fn filter_value_eq(a: &FilterValue, b: &FilterValue) -> bool {
    match (a, b) {
        (FilterValue::Null, FilterValue::Null) => true,
        (FilterValue::Bool(x), FilterValue::Bool(y)) => x == y,
        (FilterValue::I32(x), FilterValue::I32(y)) => x == y,
        (FilterValue::I64(x), FilterValue::I64(y)) => x == y,
        (FilterValue::F64(x), FilterValue::F64(y)) => {
            canonical_f64_bits(*x) == canonical_f64_bits(*y)
        }
        (FilterValue::Decimal(x), FilterValue::Decimal(y)) => x == y,
        (FilterValue::Text(x), FilterValue::Text(y)) => x == y,
        (FilterValue::Date(x), FilterValue::Date(y)) => x == y,
        (FilterValue::Time(x), FilterValue::Time(y)) => x == y,
        (FilterValue::TimestampNaive(x), FilterValue::TimestampNaive(y)) => x == y,
        (FilterValue::TimestampAware(x), FilterValue::TimestampAware(y)) => x == y,
        (FilterValue::Uuid(x), FilterValue::Uuid(y)) => x == y,
        (FilterValue::List(xs), FilterValue::List(ys)) => {
            xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| filter_value_eq(x, y))
        }
        _ => false,
    }
}

fn canonical_f64_bits(value: f64) -> u64 {
    if value == 0.0 {
        0.0f64.to_bits()
    } else if value.is_nan() {
        f64::NAN.to_bits()
    } else {
        value.to_bits()
    }
}

fn hash_filter_value<H: Hasher>(value: &FilterValue, state: &mut H) {
    std::mem::discriminant(value).hash(state);
    match value {
        FilterValue::Null => {}
        FilterValue::Bool(v) => v.hash(state),
        FilterValue::I32(v) => v.hash(state),
        FilterValue::I64(v) => v.hash(state),
        FilterValue::F64(v) => canonical_f64_bits(*v).hash(state),
        FilterValue::Decimal(v) => v.normalize().hash(state),
        FilterValue::Text(v) => v.hash(state),
        FilterValue::Date(v) => v.hash(state),
        FilterValue::Time(v) => v.hash(state),
        FilterValue::TimestampNaive(v) => v.hash(state),
        FilterValue::TimestampAware(v) => v.hash(state),
        FilterValue::Uuid(v) => v.hash(state),
        FilterValue::List(items) => {
            items.len().hash(state);
            for item in items {
                hash_filter_value(item, state);
            }
        }
    }
}

impl<R: Resource> PartialEq for QueryKey<R> {
    fn eq(&self, other: &Self) -> bool {
        self.search == other.search
            && self.sort == other.sort
            && self.filters.len() == other.filters.len()
            && self.filters.iter().zip(&other.filters).all(|(a, b)| {
                a.field == b.field && a.op == b.op && filter_value_eq(&a.value, &b.value)
            })
    }
}

impl<R: Resource> Eq for QueryKey<R> {}

impl<R: Resource> Hash for QueryKey<R> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.filters.len().hash(state);
        for clause in &self.filters {
            clause.field.hash(state);
            clause.op.hash(state);
            hash_filter_value(&clause.value, state);
        }
        self.sort.hash(state);
        self.search.hash(state);
    }
}

/// Handle identifying an observer registered on a [`QueryEntry`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObserverId(u64);

/// Callback invoked after records for a [`QueryEntry`] have been installed into
/// the [`RecordStore`].
pub type EntryObserver<R> = Arc<dyn Fn(&RecordStore<R>, &QueryEntry<R>) + Send + Sync>;

/// A planned window fetch returned by [`QueryEntry::demand_window`].
///
/// Holding a ticket means the entry has marked its slice in-flight at
/// [`Self::generation`] so duplicate demands for the same slice will not issue
/// a second fetch and late responses from invalidated generations are discarded.
pub struct FetchTicket<R: Resource> {
    key: QueryKey<R>,
    window: Window,
    generation: Generation,
}

impl<R: Resource> FetchTicket<R> {
    /// The query key this fetch belongs to.
    #[must_use]
    pub fn key(&self) -> &QueryKey<R> {
        &self.key
    }

    /// The missing window slice to fetch from the provider.
    #[must_use]
    pub fn window(&self) -> &Window {
        &self.window
    }

    /// The entry generation at which this fetch was planned.
    #[must_use]
    pub const fn generation(&self) -> Generation {
        self.generation
    }

    /// Builds [`GetListParams`] ready to pass to `DataProvider::get_list`.
    #[must_use]
    pub fn params(&self) -> GetListParams<R> {
        GetListParams {
            query: self.key.to_query(),
            window: self.window.clone(),
        }
    }
}

impl<R: Resource> Clone for FetchTicket<R> {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            window: self.window.clone(),
            generation: self.generation,
        }
    }
}

impl<R: Resource> fmt::Debug for FetchTicket<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FetchTicket")
            .field("key", &self.key)
            .field("window", &self.window)
            .field("generation", &self.generation)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NotifyMode {
    Immediate,
    Coalesce { pending: bool },
}

/// One window row ready to install at an explicit window-relative position.
pub(crate) enum PositionedInstallItem<R: Resource> {
    /// A decoded Record and its decoded identity.
    Record {
        /// Zero-based position within the fetched window.
        position: usize,
        /// Decoded Record identity.
        id: R::Id,
        /// Decoded Record value.
        record: R::Record,
    },
    /// A row that could not decode fully. When `id` is present, the fault is
    /// normalized into the record store under that identity; when absent, the
    /// fault exists only at this row position.
    Drift {
        /// Zero-based position within the fetched window.
        position: usize,
        /// The row identity when that part decoded.
        id: Option<R::Id>,
        /// The contained per-record fault.
        error: DriftError,
    },
}

impl<R: Resource> PositionedInstallItem<R> {
    fn position(&self) -> usize {
        match self {
            Self::Record { position, .. } | Self::Drift { position, .. } => *position,
        }
    }

    fn set_position(&mut self, replacement: usize) {
        match self {
            Self::Record { position, .. } | Self::Drift { position, .. } => {
                *position = replacement;
            }
        }
    }
}

/// Bounds positioned rows to the exact response span `0..items.len()`.
///
/// Positions originate outside core in provider responses, so they are treated
/// as untrusted even after the replica-level packing step. The first unique
/// in-span row at a position keeps it; out-of-span or colliding rows are moved
/// into the remaining unoccupied positions. The span and row count are equal,
/// so this total remapping always has enough slots and no row can address a
/// different window.
fn bound_positioned_items<R: Resource>(
    items: Vec<PositionedInstallItem<R>>,
) -> Vec<PositionedInstallItem<R>> {
    let total_len = items.len();
    let mut occupied = vec![false; total_len];
    let mut by_position = BTreeMap::new();
    let mut displaced = Vec::new();

    for item in items {
        let position = item.position();
        if position < total_len && !occupied[position] {
            occupied[position] = true;
            by_position.insert(position, item);
        } else {
            displaced.push(item);
        }
    }

    let mut empty_positions = (0..total_len).filter(|position| !occupied[*position]);
    for mut item in displaced {
        if let Some(position) = empty_positions.next() {
            item.set_position(position);
            by_position.insert(position, item);
        }
    }
    debug_assert_eq!(by_position.len(), total_len);
    by_position.into_values().collect()
}

enum RowRef<R: Resource> {
    Id(R::Id),
    PositionalDrift(DriftError),
}

impl<R: Resource> RowRef<R> {
    fn id(&self) -> Option<&R::Id> {
        match self {
            Self::Id(id) => Some(id),
            Self::PositionalDrift(_) => None,
        }
    }
}

/// One query entry inside a Resource Replica (ADR-005, GA-D002).
///
/// Tracks:
/// - Loaded vs in-flight row indices via coalescing [`RangeSet`]s and cursor
///   continuation tokens (in-flight deduplication).
/// - A monotonic [`Generation`] counter: invalidation increments the generation,
///   drops registered in-flight task handles (cancel-on-drop), and causes late
///   responses from older generations to be discarded.
/// - `total: Option<u64>` when the provider supports counting.
/// - A [`MemoizedView`] rebuilt only when a relevant row changes.
/// - Per-frame observer notification coalescing (RSK-09).
pub struct QueryEntry<R: Resource> {
    key: QueryKey<R>,
    generation: Generation,
    rows_generation: Generation,
    stale: bool,
    rows: BTreeMap<usize, RowRef<R>>,
    total: Option<u64>,
    next_cursor: Option<OpaqueCursor>,
    loaded_ranges: RangeSet,
    in_flight_ranges: RangeSet,
    in_flight_cursors: Vec<Option<OpaqueCursor>>,
    loaded_cursors: Vec<Option<OpaqueCursor>>,
    in_flight_tasks: Vec<Box<dyn Any + Send + Sync>>,
    observers: Vec<(ObserverId, EntryObserver<R>)>,
    next_observer_id: u64,
    notify_mode: NotifyMode,
    view: Option<MemoizedView<R>>,
    view_dirty: bool,
    view_store_revision: u64,
    view_version: u64,
    view_rebuild_count: u64,
}

impl<R: Resource> QueryEntry<R> {
    /// Creates an empty query entry for `key`.
    #[must_use]
    pub fn new(key: QueryKey<R>) -> Self {
        Self {
            key,
            generation: Generation::ZERO,
            rows_generation: Generation::ZERO,
            stale: false,
            rows: BTreeMap::new(),
            total: None,
            next_cursor: None,
            loaded_ranges: RangeSet::new(),
            in_flight_ranges: RangeSet::new(),
            in_flight_cursors: Vec::new(),
            loaded_cursors: Vec::new(),
            in_flight_tasks: Vec::new(),
            observers: Vec::new(),
            next_observer_id: 1,
            notify_mode: NotifyMode::Immediate,
            view: None,
            view_dirty: true,
            view_store_revision: 0,
            view_version: 0,
            view_rebuild_count: 0,
        }
    }

    /// The pinned `(filter, sort, search)` identity of this entry.
    #[must_use]
    pub fn key(&self) -> &QueryKey<R> {
        &self.key
    }

    /// Current monotonic generation of this entry.
    #[must_use]
    pub const fn generation(&self) -> Generation {
        self.generation
    }

    /// Whether this entry has been marked stale and needs a fresh fetch.
    #[must_use]
    pub const fn is_stale(&self) -> bool {
        self.stale
    }

    /// Marks this entry stale, increments its [`Generation`], clears in-flight
    /// and loaded window coverage, and drops all registered in-flight task
    /// handles (cancel-on-drop semantics).
    ///
    /// Previously loaded rows remain readable (serve-stale-then-refresh) until
    /// the first response of the new generation installs.
    pub fn invalidate(&mut self) -> Generation {
        self.generation = self.generation.next();
        self.stale = true;
        self.loaded_ranges.clear();
        self.in_flight_ranges.clear();
        self.loaded_cursors.clear();
        self.in_flight_cursors.clear();
        // Dropping task handles cancels in-flight substrate tasks.
        self.in_flight_tasks.clear();
        self.generation
    }

    /// Attaches an in-flight task handle (for example a `gpui::Task` or custom
    /// cancellation guard) to `generation`.
    ///
    /// If `generation` is already stale, `task` is dropped immediately and
    /// `false` is returned. Otherwise the handle is retained until
    /// [`Self::invalidate`] or until all in-flight fetches settle.
    pub fn register_in_flight_task(
        &mut self,
        generation: Generation,
        task: impl Any + Send + Sync + 'static,
    ) -> bool {
        if generation != self.generation {
            drop(task);
            return false;
        }
        self.in_flight_tasks.push(Box::new(task));
        true
    }

    /// Number of retained in-flight task handles.
    #[must_use]
    pub fn in_flight_task_count(&self) -> usize {
        self.in_flight_tasks.len()
    }

    /// Registers an observer notified after records install into the store.
    pub fn observe(
        &mut self,
        observer: impl Fn(&RecordStore<R>, &Self) + Send + Sync + 'static,
    ) -> ObserverId {
        let id = ObserverId(self.next_observer_id);
        self.next_observer_id = self.next_observer_id.saturating_add(1);
        self.observers.push((id, Arc::new(observer)));
        id
    }

    /// Removes a previously registered observer; returns whether it was found.
    pub fn unobserve(&mut self, id: ObserverId) -> bool {
        if let Some(pos) = self.observers.iter().position(|(oid, _)| *oid == id) {
            self.observers.remove(pos);
            true
        } else {
            false
        }
    }

    /// Number of currently registered observers on this entry.
    #[must_use]
    pub fn observer_count(&self) -> usize {
        self.observers.len()
    }

    /// Enables or disables per-frame notification coalescing (RSK-09).
    ///
    /// When enabled, installs and in-place patches mark a pending notification
    /// instead of invoking observers immediately; calling
    /// [`Self::flush_notifications`] at frame end emits at most one notification.
    pub fn set_coalesce_notifications(&mut self, enabled: bool) {
        self.notify_mode = match (enabled, self.notify_mode) {
            (true, NotifyMode::Coalesce { pending }) => NotifyMode::Coalesce { pending },
            (true, NotifyMode::Immediate) => NotifyMode::Coalesce { pending: false },
            (false, _) => NotifyMode::Immediate,
        };
    }

    /// Whether per-frame notification coalescing is currently enabled.
    #[must_use]
    pub const fn is_coalescing(&self) -> bool {
        matches!(self.notify_mode, NotifyMode::Coalesce { .. })
    }

    /// Whether an observer notification is queued for the next frame flush.
    #[must_use]
    pub const fn has_pending_notification(&self) -> bool {
        matches!(self.notify_mode, NotifyMode::Coalesce { pending: true })
    }

    /// Flushes a coalesced notification for the current frame, emitting at most
    /// one observer notification if any change occurred since the last flush.
    ///
    /// Returns `true` if observers were notified.
    pub fn flush_notifications(&mut self, store: &RecordStore<R>) -> bool {
        if let NotifyMode::Coalesce { pending } = &mut self.notify_mode
            && *pending
        {
            *pending = false;
            self.notify(store);
            return true;
        }
        false
    }

    /// Demands a visible [`Window`], returning only the missing, non-in-flight
    /// slices that must be fetched.
    ///
    /// Each returned [`FetchTicket`] is tagged with [`Self::generation`] and
    /// recorded as in-flight immediately so a subsequent demand for the same or
    /// overlapping slice does not issue a duplicate fetch.
    pub fn demand_window(&mut self, window: Window) -> Vec<FetchTicket<R>> {
        match window {
            Window::Range { offset, len } => {
                if len == 0 {
                    return Vec::new();
                }
                let end = offset.saturating_add(len);
                let covered = self.loaded_ranges.union(&self.in_flight_ranges);
                let missing = covered.difference(offset..end);
                let mut tickets = Vec::with_capacity(missing.len());
                for range in missing {
                    let slice = Window::Range {
                        offset: range.start,
                        len: range.end - range.start,
                    };
                    self.in_flight_ranges.insert(range);
                    tickets.push(FetchTicket {
                        key: self.key.clone(),
                        window: slice,
                        generation: self.generation,
                    });
                }
                tickets
            }
            Window::Cursor { after, len } => {
                if len == 0
                    || self.in_flight_cursors.contains(&after)
                    || self.loaded_cursors.contains(&after)
                {
                    return Vec::new();
                }
                self.in_flight_cursors.push(after.clone());
                vec![FetchTicket {
                    key: self.key.clone(),
                    window: Window::Cursor { after, len },
                    generation: self.generation,
                }]
            }
        }
    }

    /// Demands the next sequential cursor page using [`Self::next_cursor`].
    ///
    /// Returns `None` if there is no continuation cursor, `len == 0`, or that
    /// cursor is already loaded or in flight.
    pub fn demand_next_cursor(&mut self, len: usize) -> Option<FetchTicket<R>> {
        let next = self.next_cursor.clone()?;
        let mut tickets = self.demand_window(Window::Cursor {
            after: Some(next),
            len,
        });
        tickets.pop()
    }

    /// Whether the provider returned a continuation cursor for another page.
    #[must_use]
    pub fn has_more_cursor(&self) -> bool {
        self.next_cursor.is_some()
    }

    /// Clears the in-flight marker for a failed or cancelled fetch without
    /// installing rows or notifying observers.
    pub fn cancel_in_flight(&mut self, window: &Window) {
        self.clear_in_flight(window);
        if self.in_flight_count() == 0 {
            self.in_flight_tasks.clear();
        }
    }

    /// Generation-checked variant of [`Self::cancel_in_flight`]: ignores
    /// cancellations from already-superseded generations.
    pub fn cancel_in_flight_for_generation(&mut self, generation: Generation, window: &Window) {
        if generation != self.generation {
            return;
        }
        self.cancel_in_flight(window);
    }

    /// Installs fetched records into `store` first, maps their row indices in
    /// this entry, clears the in-flight marker, and then notifies observers
    /// (or queues a coalesced frame notification).
    ///
    /// The contiguous `items` form positions item `i` at window-relative
    /// position `i`.
    pub fn install_window(
        &mut self,
        store: &mut RecordStore<R>,
        window: &Window,
        items: Vec<InstallItem<R>>,
        total: Option<usize>,
        next: Option<OpaqueCursor>,
    ) {
        let total_u64 = total.map(|t| t as u64);
        let _ = self.install_window_for_generation(
            store,
            self.generation,
            window,
            items,
            total_u64,
            next,
        );
    }

    /// Generation-checked window install (ADR-005) for contiguous rows.
    ///
    /// If `generation != self.generation`, the late response is discarded
    /// without touching `store`, `rows`, in-flight markers, or observers.
    pub fn install_window_for_generation(
        &mut self,
        store: &mut RecordStore<R>,
        generation: Generation,
        window: &Window,
        items: Vec<InstallItem<R>>,
        total: Option<u64>,
        next: Option<OpaqueCursor>,
    ) -> InstallOutcome {
        let positioned = items
            .into_iter()
            .enumerate()
            .map(|(position, (id, item))| match item {
                Ok(record) => PositionedInstallItem::Record {
                    position,
                    id,
                    record,
                },
                Err(error) => PositionedInstallItem::Drift {
                    position,
                    id: Some(id),
                    error,
                },
            })
            .collect();
        self.install_positioned_window_for_generation(
            store, generation, window, positioned, total, next,
        )
    }

    /// Generation-checked window install for rows carrying explicit
    /// window-relative positions (X3 drifted-row containment).
    ///
    /// Identified rows install into `store` before row mappings or observer
    /// notification. A drifted row with no decodable identity is retained as a
    /// positional fault in this entry so it still occupies exactly one row.
    ///
    /// Positions are untrusted input. They are first remapped into unique slots
    /// of `0..items.len()`: the first unique in-span row keeps its position,
    /// while out-of-span or colliding rows occupy positions left over. All row
    /// writes therefore stay inside `base_offset..base_offset + items.len()` and
    /// cannot overwrite rows belonging to another window outside that span.
    pub(crate) fn install_positioned_window_for_generation(
        &mut self,
        store: &mut RecordStore<R>,
        generation: Generation,
        window: &Window,
        items: Vec<PositionedInstallItem<R>>,
        total: Option<u64>,
        next: Option<OpaqueCursor>,
    ) -> InstallOutcome {
        if generation != self.generation {
            return InstallOutcome::StaleDiscarded {
                ticket_generation: generation,
                current_generation: self.generation,
            };
        }

        // First install of a new generation replaces the stale row map.
        if self.rows_generation != self.generation {
            self.rows.clear();
            self.next_cursor = None;
            self.rows_generation = self.generation;
            self.view_dirty = true;
        }

        let base_offset = match window {
            Window::Range { offset, .. } => *offset,
            Window::Cursor { after, .. } => {
                if !self.loaded_cursors.contains(after) {
                    self.loaded_cursors.push(after.clone());
                }
                self.rows.keys().next_back().map_or(0, |last| last + 1)
            }
        };

        let items = bound_positioned_items(items);
        let count = items.len();
        let mut installed_rows = Vec::with_capacity(count);
        for item in items {
            match item {
                PositionedInstallItem::Record {
                    position,
                    id,
                    record,
                } => {
                    store.install_record(id.clone(), record);
                    installed_rows.push((position, RowRef::Id(id)));
                }
                PositionedInstallItem::Drift {
                    position,
                    id: Some(id),
                    error,
                } => {
                    store.install_drift(id.clone(), error);
                    installed_rows.push((position, RowRef::Id(id)));
                }
                PositionedInstallItem::Drift {
                    position,
                    id: None,
                    error,
                } => {
                    installed_rows.push((position, RowRef::PositionalDrift(error)));
                }
            }
        }

        // Step 2: Expose the installed rows in the entry and update coverage.
        for (position, row) in installed_rows {
            self.rows.insert(base_offset.saturating_add(position), row);
        }
        if let Window::Range { offset, len } = window {
            let covered_end = offset.saturating_add(count.max(*len));
            self.loaded_ranges.insert(*offset..covered_end);
        }
        if total.is_some() {
            self.total = total;
        }
        self.next_cursor = next;
        self.stale = false;
        self.clear_in_flight(window);
        if self.in_flight_count() == 0 {
            self.in_flight_tasks.clear();
        }
        self.view_dirty = true;

        // Step 3: Notify observers (or queue coalesced frame notification)
        // only after both store and entry are updated.
        self.emit_or_queue_notification(store);

        InstallOutcome::Installed { count, generation }
    }

    /// Notifies all registered observers of a change visible through this entry
    /// (such as an optimistic overlay stage, rollback, or confirmation).
    pub fn notify(&self, store: &RecordStore<R>) {
        for (_, observer) in &self.observers {
            observer(store, self);
        }
    }

    /// Emits a notification immediately, or marks one pending when per-frame
    /// coalescing is active.
    pub fn emit_or_queue_notification(&mut self, store: &RecordStore<R>) {
        match &mut self.notify_mode {
            NotifyMode::Coalesce { pending } => *pending = true,
            NotifyMode::Immediate => self.notify(store),
        }
    }

    /// Returns the memoized joined view for this entry, rebuilding it ONLY if
    /// the entry's row mapping changed or a record present in this entry was
    /// modified in `store` since the last build.
    pub fn memoized_view(&mut self, store: &RecordStore<R>) -> &MemoizedView<R> {
        let store_rev = store.revision();
        let needs_rebuild = if self.view.is_none() || self.view_dirty {
            true
        } else if store_rev != self.view_store_revision {
            self.rows.values().filter_map(RowRef::id).any(|id| {
                store
                    .record_revision(id)
                    .is_some_and(|rev| rev > self.view_store_revision)
            })
        } else {
            false
        };

        if needs_rebuild {
            let mut joined = BTreeMap::new();
            for (&row_idx, row) in &self.rows {
                match row {
                    RowRef::Id(id) => {
                        if let Some(slot) = store.get(id) {
                            joined.insert(row_idx, slot);
                        }
                    }
                    RowRef::PositionalDrift(error) => {
                        joined.insert(row_idx, Err(error.clone()));
                    }
                }
            }
            self.view_version = self.view_version.saturating_add(1);
            self.view_rebuild_count = self.view_rebuild_count.saturating_add(1);
            self.view = Some(MemoizedView {
                generation: self.rows_generation,
                version: self.view_version,
                rows: joined,
            });
            self.view_dirty = false;
        }
        self.view_store_revision = store_rev;

        // `self.view` is guaranteed `Some` after the branch above.
        #[allow(clippy::expect_used)]
        self.view
            .as_ref()
            .unwrap_or_else(|| unreachable!("memoized_view initialized above"))
    }

    /// Patches the memoized view in place for `id` (display-only change)
    /// without bumping generation or triggering a refetch.
    ///
    /// Returns `true` if `id` is present in this entry.
    pub fn patch_record_in_place(&mut self, id: &R::Id, store: &RecordStore<R>) -> bool {
        let matching_indices: Vec<usize> = self
            .rows
            .iter()
            .filter_map(|(&idx, row)| (row.id() == Some(id)).then_some(idx))
            .collect();
        if matching_indices.is_empty() {
            return false;
        }

        if let Some(view) = &mut self.view {
            for idx in matching_indices {
                match store.get(id) {
                    Some(slot) => {
                        view.rows.insert(idx, slot);
                    }
                    None => {
                        view.rows.remove(&idx);
                    }
                }
            }
            self.view_version = self.view_version.saturating_add(1);
            view.version = self.view_version;
            self.view_store_revision = store.revision();
        } else {
            self.view_dirty = true;
        }

        self.emit_or_queue_notification(store);
        true
    }

    /// Whether `id` appears anywhere in this entry's loaded rows.
    #[must_use]
    pub fn contains_record_id(&self, id: &R::Id) -> bool {
        self.rows
            .values()
            .filter_map(RowRef::id)
            .any(|row_id| row_id == id)
    }

    /// Total number of full memoized-view rebuilds performed on this entry.
    #[must_use]
    pub const fn view_rebuild_count(&self) -> u64 {
        self.view_rebuild_count
    }

    /// Returns the id mapped at `row_index`, if that row has been installed
    /// with a decodable identity.
    #[must_use]
    pub fn row_id(&self, row_index: usize) -> Option<&R::Id> {
        self.rows.get(&row_index).and_then(RowRef::id)
    }

    /// Reads the effective record slot (overlay or server truth) at `row_index`.
    /// A positional drift fault is returned directly when its row identity did
    /// not decode.
    #[must_use]
    pub fn row(&self, row_index: usize, store: &RecordStore<R>) -> Option<RecordSlot<R>> {
        match self.rows.get(&row_index)? {
            RowRef::Id(id) => store.get(id),
            RowRef::PositionalDrift(error) => Some(Err(error.clone())),
        }
    }

    /// Whether `row_index` is currently loaded for the active generation.
    #[must_use]
    pub fn is_row_loaded(&self, row_index: usize) -> bool {
        if self.stale {
            self.loaded_ranges.contains(row_index)
        } else {
            self.rows.contains_key(&row_index)
        }
    }

    /// Whether `row_index` is covered by an in-flight range fetch.
    #[must_use]
    pub fn is_row_in_flight(&self, row_index: usize) -> bool {
        self.in_flight_ranges.contains(row_index)
    }

    /// Loaded row-index coverage set for the active generation.
    #[must_use]
    pub fn loaded_ranges(&self) -> &RangeSet {
        &self.loaded_ranges
    }

    /// In-flight row-index coverage set for the active generation.
    #[must_use]
    pub fn in_flight_ranges(&self) -> &RangeSet {
        &self.in_flight_ranges
    }

    /// Number of loaded rows in this entry.
    #[must_use]
    pub fn loaded_len(&self) -> usize {
        self.rows.len()
    }

    /// Known total row count, when the provider supports counting.
    #[must_use]
    pub fn total(&self) -> Option<usize> {
        self.total.and_then(|t| usize::try_from(t).ok())
    }

    /// Known total row count as `u64`, when the provider supports counting.
    #[must_use]
    pub const fn total_u64(&self) -> Option<u64> {
        self.total
    }

    /// Continuation cursor returned by the last cursor fetch, if any.
    #[must_use]
    pub fn next_cursor(&self) -> Option<&OpaqueCursor> {
        self.next_cursor.as_ref()
    }

    /// Number of currently in-flight fetches on this entry.
    #[must_use]
    pub fn in_flight_count(&self) -> usize {
        self.in_flight_ranges.interval_count() + self.in_flight_cursors.len()
    }

    fn clear_in_flight(&mut self, window: &Window) {
        match window {
            Window::Range { offset, len } => {
                let target = *offset..offset.saturating_add(*len);
                self.in_flight_ranges.remove(target);
            }
            Window::Cursor { after, .. } => {
                if let Some(pos) = self.in_flight_cursors.iter().position(|c| c == after) {
                    self.in_flight_cursors.remove(pos);
                }
            }
        }
    }
}

impl<R: Resource> fmt::Debug for QueryEntry<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueryEntry")
            .field("key", &self.key)
            .field("generation", &self.generation)
            .field("stale", &self.stale)
            .field("loaded_len", &self.rows.len())
            .field("total", &self.total)
            .field("in_flight_count", &self.in_flight_count())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;
    use crate::provider::FieldIdent;

    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct Item {
        id: u64,
        name: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[allow(dead_code)]
    enum ItemField {
        Id,
        Name,
    }

    impl FieldIdent for ItemField {
        const COUNT: usize = 2;

        fn index(self) -> usize {
            self as usize
        }

        fn name(self) -> &'static str {
            match self {
                Self::Id => "id",
                Self::Name => "name",
            }
        }
    }

    struct Items;

    impl Resource for Items {
        const KEY: &'static str = "items";
        type Record = Item;
        type Id = u64;
        type Field = ItemField;
        type CreatePayload = String;
    }

    struct DropFlag(Arc<AtomicBool>);
    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn in_flight_range_dedup_splits_only_missing_subranges() {
        let mut entry = QueryEntry::<Items>::new(QueryKey::from_query(&Query::new()));
        let first = entry.demand_window(Window::Range {
            offset: 10,
            len: 20,
        });
        assert_eq!(first.len(), 1);
        assert_eq!(
            first[0].window(),
            &Window::Range {
                offset: 10,
                len: 20
            }
        );

        // Overlapping demand [0..40) must only request [0..10) and [30..40).
        let second = entry.demand_window(Window::Range { offset: 0, len: 40 });
        assert_eq!(second.len(), 2);
        assert_eq!(second[0].window(), &Window::Range { offset: 0, len: 10 });
        assert_eq!(
            second[1].window(),
            &Window::Range {
                offset: 30,
                len: 10
            }
        );

        // Re-demanding any covered range issues nothing.
        assert!(
            entry
                .demand_window(Window::Range { offset: 0, len: 40 })
                .is_empty()
        );
    }

    #[test]
    fn invalidation_bumps_generation_drops_tasks_and_discards_stale_response() {
        let mut store = RecordStore::<Items>::new();
        let mut entry = QueryEntry::<Items>::new(QueryKey::from_query(&Query::new()));
        let notifications = Arc::new(AtomicUsize::new(0));
        let n_ref = Arc::clone(&notifications);
        entry.observe(move |_, _| {
            n_ref.fetch_add(1, Ordering::SeqCst);
        });

        let gen0 = entry.generation();
        let stale_tickets = entry.demand_window(Window::Range { offset: 0, len: 2 });
        assert_eq!(stale_tickets.len(), 1);
        assert_eq!(stale_tickets[0].generation(), gen0);

        // Attach a cancel-on-drop task handle to gen0.
        let cancelled = Arc::new(AtomicBool::new(false));
        assert!(entry.register_in_flight_task(gen0, DropFlag(Arc::clone(&cancelled))));
        assert!(!cancelled.load(Ordering::SeqCst));

        // Invalidate while gen0 fetch is in flight -> bumps generation and drops task.
        let gen1 = entry.invalidate();
        assert!(gen1 > gen0);
        assert!(cancelled.load(Ordering::SeqCst));
        assert!(entry.is_stale());
        assert_eq!(entry.in_flight_count(), 0);

        // Demand and install fresh gen1 data first.
        let fresh_tickets = entry.demand_window(Window::Range { offset: 0, len: 1 });
        assert_eq!(fresh_tickets.len(), 1);
        assert_eq!(fresh_tickets[0].generation(), gen1);
        let outcome = entry.install_window_for_generation(
            &mut store,
            fresh_tickets[0].generation(),
            fresh_tickets[0].window(),
            vec![(
                1,
                Ok(Item {
                    id: 1,
                    name: "fresh".to_owned(),
                }),
            )],
            Some(1),
            None,
        );
        assert_eq!(
            outcome,
            InstallOutcome::Installed {
                count: 1,
                generation: gen1
            }
        );
        assert_eq!(notifications.load(Ordering::SeqCst), 1);

        // Late stale gen0 response arrives -> discarded; store & observers untouched.
        let stale_outcome = entry.install_window_for_generation(
            &mut store,
            stale_tickets[0].generation(),
            stale_tickets[0].window(),
            vec![(
                1,
                Ok(Item {
                    id: 1,
                    name: "stale-zombie".to_owned(),
                }),
            )],
            Some(99),
            None,
        );
        assert_eq!(
            stale_outcome,
            InstallOutcome::StaleDiscarded {
                ticket_generation: gen0,
                current_generation: gen1,
            }
        );
        assert_eq!(notifications.load(Ordering::SeqCst), 1);
        assert_eq!(entry.total_u64(), Some(1));
        assert_eq!(
            entry.row(0, &store).expect("row").expect("ok").name,
            "fresh"
        );
    }

    #[test]
    fn cursor_continuation_loads_sequential_pages_and_dedups() {
        let mut store = RecordStore::<Items>::new();
        let mut entry = QueryEntry::<Items>::new(QueryKey::from_query(&Query::new()));

        let page1 = entry.demand_window(Window::Cursor {
            after: None,
            len: 2,
        });
        assert_eq!(page1.len(), 1);
        // Duplicate initial cursor demand is deduplicated.
        assert!(
            entry
                .demand_window(Window::Cursor {
                    after: None,
                    len: 2,
                })
                .is_empty()
        );

        let cursor_1 = OpaqueCursor(vec![1, 2, 3].into_boxed_slice());
        entry.install_window(
            &mut store,
            page1[0].window(),
            vec![
                (
                    1,
                    Ok(Item {
                        id: 1,
                        name: "a".into(),
                    }),
                ),
                (
                    2,
                    Ok(Item {
                        id: 2,
                        name: "b".into(),
                    }),
                ),
            ],
            None,
            Some(cursor_1.clone()),
        );
        assert!(entry.has_more_cursor());
        assert_eq!(entry.total_u64(), None);

        let page2 = entry.demand_next_cursor(2).expect("next page ticket");
        assert_eq!(
            page2.window(),
            &Window::Cursor {
                after: Some(cursor_1),
                len: 2,
            }
        );
        // In-flight dedup on continuation cursor.
        assert!(entry.demand_next_cursor(2).is_none());

        entry.install_window(
            &mut store,
            page2.window(),
            vec![(
                3,
                Ok(Item {
                    id: 3,
                    name: "c".into(),
                }),
            )],
            None,
            None,
        );
        assert!(!entry.has_more_cursor());
        assert_eq!(entry.loaded_len(), 3);
        assert_eq!(entry.row(2, &store).expect("row 2").expect("ok").id, 3);
    }

    #[test]
    fn memoized_view_rebuilds_only_on_relevant_record_change() {
        let mut store = RecordStore::<Items>::new();
        let mut entry = QueryEntry::<Items>::new(QueryKey::from_query(&Query::new()));
        let tickets = entry.demand_window(Window::Range { offset: 0, len: 1 });
        entry.install_window(
            &mut store,
            tickets[0].window(),
            vec![(
                1,
                Ok(Item {
                    id: 1,
                    name: "v1".into(),
                }),
            )],
            Some(1),
            None,
        );

        let v1 = entry.memoized_view(&store).version();
        assert_eq!(entry.view_rebuild_count(), 1);

        // Unrelated record 999 installed into store -> no rebuild!
        store.install_record(
            999,
            Item {
                id: 999,
                name: "other".into(),
            },
        );
        let v2 = entry.memoized_view(&store).version();
        assert_eq!(v2, v1);
        assert_eq!(entry.view_rebuild_count(), 1);

        // Record 1 updated in store -> rebuilds once!
        store.install_record(
            1,
            Item {
                id: 1,
                name: "v2".into(),
            },
        );
        let view = entry.memoized_view(&store);
        assert_eq!(view.get(0).expect("row 0").as_ref().expect("ok").name, "v2");
        assert_eq!(entry.view_rebuild_count(), 2);
    }

    #[test]
    fn per_frame_notification_coalescing_emits_at_most_once_per_frame() {
        let mut store = RecordStore::<Items>::new();
        let mut entry = QueryEntry::<Items>::new(QueryKey::from_query(&Query::new()));
        entry.set_coalesce_notifications(true);

        let notifications = Arc::new(AtomicUsize::new(0));
        let n_ref = Arc::clone(&notifications);
        entry.observe(move |_, _| {
            n_ref.fetch_add(1, Ordering::SeqCst);
        });

        // Three installs in one frame.
        for offset in 0..3 {
            let t = entry.demand_window(Window::Range { offset, len: 1 });
            entry.install_window(
                &mut store,
                t[0].window(),
                vec![(
                    offset as u64,
                    Ok(Item {
                        id: offset as u64,
                        name: format!("item-{offset}"),
                    }),
                )],
                Some(3),
                None,
            );
        }

        // Not notified yet; one pending notification queued.
        assert_eq!(notifications.load(Ordering::SeqCst), 0);
        assert!(entry.has_pending_notification());

        // Frame flush delivers exactly one notification.
        assert!(entry.flush_notifications(&store));
        assert_eq!(notifications.load(Ordering::SeqCst), 1);
        assert!(!entry.has_pending_notification());

        // Second flush with no new changes emits zero notifications.
        assert!(!entry.flush_notifications(&store));
        assert_eq!(notifications.load(Ordering::SeqCst), 1);
    }
}
