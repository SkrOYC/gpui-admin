//! Pinned replica query-entry contract (`tech-spec/contracts/replica-entry.md`).
//!
//! This module defines the five pinned entities under ADR-005:
//! - [`QueryKey`]: entry identity keyed by `(filter, sort, search)`.
//! - [`QueryEntry`]: windowed demand without duplicate in-flight fetches.
//! - [`RecordStore`]: immutable `Arc<R::Record>` store with per-record
//!   [`DriftError`] containment and read-time overlay support.
//! - Observer registration and post-install notification ([`ObserverId`],
//!   [`EntryObserver`]).
//! - [`DriftError`]: contained per-record fault that leaves sibling records
//!   usable.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use crate::provider::{
    FilterClause, FilterValue, GetListParams, OpaqueCursor, Query, Resource, SortDir, Window,
};

/// Contained per-record drift fault (ADR-005, CAP-010).
///
/// A record that cannot be installed is stored as `Err(DriftError)` in the
/// replica record store so sibling records remain installed and usable.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("record drift: {message}")]
pub struct DriftError {
    /// Human-readable description of the drift fault.
    message: String,
    /// Optional canonical field name associated with the fault.
    field: Option<String>,
}

impl DriftError {
    /// Creates a drift fault with `message`.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: None,
        }
    }

    /// Creates a drift fault attributed to a specific `field`.
    #[must_use]
    pub fn on_field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: Some(field.into()),
        }
    }

    /// The fault description.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The optional canonical field name associated with this fault.
    #[must_use]
    pub fn field(&self) -> Option<&str> {
        self.field.as_deref()
    }
}

/// One slot in the replica record store: either an immutable record or a
/// contained per-record drift fault (ADR-005).
pub type RecordSlot<R> = Result<Arc<<R as Resource>::Record>, DriftError>;

/// One decoded item ready to install into a [`RecordStore`]: its identity paired
/// with either the record or a contained per-record [`DriftError`].
pub type InstallItem<R> = (
    <R as Resource>::Id,
    Result<<R as Resource>::Record, DriftError>,
);

/// Immutable record store for a single [`Resource`] (ADR-005).
///
/// Server truth is stored as `HashMap<R::Id, Result<Arc<R::Record>, DriftError>>`
/// so installs are pointer swaps of an `Arc` and malformed records are
/// contained per-record without failing the query entry.
///
/// A read-time pending overlay layer holds optimistic updates by id; removing
/// an overlay restores server truth by subtraction.
pub struct RecordStore<R: Resource> {
    truth: HashMap<R::Id, RecordSlot<R>>,
    overlays: HashMap<R::Id, Arc<R::Record>>,
}

impl<R: Resource> RecordStore<R> {
    /// Creates an empty record store.
    #[must_use]
    pub fn new() -> Self {
        Self {
            truth: HashMap::new(),
            overlays: HashMap::new(),
        }
    }

    /// Installs canonical server truth for `id`, returning the stored `Arc`.
    pub fn install_record(&mut self, id: R::Id, record: R::Record) -> Arc<R::Record> {
        let arc = Arc::new(record);
        self.truth.insert(id, Ok(Arc::clone(&arc)));
        arc
    }

    /// Installs a contained per-record [`DriftError`] for `id`.
    pub fn install_drift(&mut self, id: R::Id, error: DriftError) {
        self.truth.insert(id, Err(error));
    }

    /// Reads the canonical server truth slot for `id`, ignoring any pending overlay.
    #[must_use]
    pub fn get_truth(&self, id: &R::Id) -> Option<&RecordSlot<R>> {
        self.truth.get(id)
    }

    /// Reads the effective record for `id`: the staged overlay if present,
    /// otherwise the canonical truth slot.
    #[must_use]
    pub fn get(&self, id: &R::Id) -> Option<RecordSlot<R>> {
        if let Some(overlay) = self.overlays.get(id) {
            return Some(Ok(Arc::clone(overlay)));
        }
        self.truth.get(id).cloned()
    }

    /// Stages an optimistic overlay for `id`, immediately visible via [`Self::get`].
    pub fn stage_overlay(&mut self, id: R::Id, record: R::Record) -> Arc<R::Record> {
        let arc = Arc::new(record);
        self.overlays.insert(id, Arc::clone(&arc));
        arc
    }

    /// Removes any staged overlay for `id`, restoring server truth by subtraction.
    pub fn clear_overlay(&mut self, id: &R::Id) -> Option<Arc<R::Record>> {
        self.overlays.remove(id)
    }

    /// Whether `id` currently has a staged optimistic overlay.
    #[must_use]
    pub fn has_overlay(&self, id: &R::Id) -> bool {
        self.overlays.contains_key(id)
    }

    /// Number of records (including drift slots) installed in server truth.
    #[must_use]
    pub fn len(&self) -> usize {
        self.truth.len()
    }

    /// Whether no server truth records are installed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.truth.is_empty()
    }
}

impl<R: Resource> Default for RecordStore<R> {
    fn default() -> Self {
        Self::new()
    }
}

impl<R: Resource> fmt::Debug for RecordStore<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecordStore")
            .field("resource", &R::KEY)
            .field("truth_count", &self.truth.len())
            .field("overlay_count", &self.overlays.len())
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
/// Holding a ticket means the entry has marked its slice in-flight so
/// duplicate demands for the same slice will not issue a second fetch.
pub struct FetchTicket<R: Resource> {
    key: QueryKey<R>,
    window: Window,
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
        }
    }
}

impl<R: Resource> fmt::Debug for FetchTicket<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FetchTicket")
            .field("key", &self.key)
            .field("window", &self.window)
            .finish()
    }
}

/// One query entry inside a Resource Replica.
///
/// Tracks which row indices are loaded, which ranges or cursors are currently
/// in flight (deduplicating overlapping demands), and the observers to notify
/// once fetched records have been installed into the [`RecordStore`].
pub struct QueryEntry<R: Resource> {
    key: QueryKey<R>,
    rows: BTreeMap<usize, R::Id>,
    total: Option<usize>,
    next_cursor: Option<OpaqueCursor>,
    in_flight_ranges: Vec<Range<usize>>,
    in_flight_cursors: Vec<Option<OpaqueCursor>>,
    loaded_cursors: Vec<Option<OpaqueCursor>>,
    observers: Vec<(ObserverId, EntryObserver<R>)>,
    next_observer_id: u64,
}

impl<R: Resource> QueryEntry<R> {
    /// Creates an empty query entry for `key`.
    #[must_use]
    pub fn new(key: QueryKey<R>) -> Self {
        Self {
            key,
            rows: BTreeMap::new(),
            total: None,
            next_cursor: None,
            in_flight_ranges: Vec::new(),
            in_flight_cursors: Vec::new(),
            loaded_cursors: Vec::new(),
            observers: Vec::new(),
            next_observer_id: 1,
        }
    }

    /// The pinned `(filter, sort, search)` identity of this entry.
    #[must_use]
    pub fn key(&self) -> &QueryKey<R> {
        &self.key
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

    /// Demands a visible [`Window`], returning only the missing, non-in-flight
    /// slices that must be fetched.
    ///
    /// Each returned [`FetchTicket`] is recorded as in-flight immediately so a
    /// subsequent demand for the same or overlapping slice does not issue a
    /// duplicate fetch.
    pub fn demand_window(&mut self, window: Window) -> Vec<FetchTicket<R>> {
        match window {
            Window::Range { offset, len } => {
                if len == 0 {
                    return Vec::new();
                }
                let end = offset.saturating_add(len);
                let missing = self.missing_ranges(offset..end);
                let mut tickets = Vec::with_capacity(missing.len());
                for range in missing {
                    let slice = Window::Range {
                        offset: range.start,
                        len: range.end - range.start,
                    };
                    self.in_flight_ranges.push(range);
                    tickets.push(FetchTicket {
                        key: self.key.clone(),
                        window: slice,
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
                }]
            }
        }
    }

    /// Clears the in-flight marker for a failed or cancelled fetch without
    /// installing rows or notifying observers.
    pub fn cancel_in_flight(&mut self, window: &Window) {
        self.clear_in_flight(window);
    }

    /// Installs fetched records into `store` first, maps their row indices in
    /// this entry, clears the in-flight marker, and then notifies observers.
    pub fn install_window(
        &mut self,
        store: &mut RecordStore<R>,
        window: &Window,
        items: Vec<InstallItem<R>>,
        total: Option<usize>,
        next: Option<OpaqueCursor>,
    ) {
        let base_offset = match window {
            Window::Range { offset, .. } => *offset,
            Window::Cursor { after, .. } => {
                if !self.loaded_cursors.contains(after) {
                    self.loaded_cursors.push(after.clone());
                }
                self.rows.keys().next_back().map_or(0, |last| last + 1)
            }
        };

        // Step 1: Install every record (or contained per-record drift) into
        // the immutable RecordStore BEFORE updating row mappings or notifying.
        let mut installed_ids = Vec::with_capacity(items.len());
        for (id, item) in items {
            match item {
                Ok(record) => {
                    store.install_record(id.clone(), record);
                }
                Err(drift) => {
                    store.install_drift(id.clone(), drift);
                }
            }
            installed_ids.push(id);
        }

        // Step 2: Expose the installed rows in the entry and clear in-flight.
        for (i, id) in installed_ids.into_iter().enumerate() {
            self.rows.insert(base_offset + i, id);
        }
        if total.is_some() {
            self.total = total;
        }
        self.next_cursor = next;
        self.clear_in_flight(window);

        // Step 3: Notify observers only after both store and entry are updated.
        self.notify(store);
    }

    /// Notifies all registered observers of a change visible through this entry
    /// (such as an optimistic overlay stage, rollback, or confirmation).
    pub fn notify(&self, store: &RecordStore<R>) {
        for (_, observer) in &self.observers {
            observer(store, self);
        }
    }

    /// Returns the id mapped at `row_index`, if that row has been installed.
    #[must_use]
    pub fn row_id(&self, row_index: usize) -> Option<&R::Id> {
        self.rows.get(&row_index)
    }

    /// Reads the effective record slot (overlay or server truth) at `row_index`.
    #[must_use]
    pub fn row(&self, row_index: usize, store: &RecordStore<R>) -> Option<RecordSlot<R>> {
        let id = self.rows.get(&row_index)?;
        store.get(id)
    }

    /// Whether `row_index` is currently loaded.
    #[must_use]
    pub fn is_row_loaded(&self, row_index: usize) -> bool {
        self.rows.contains_key(&row_index)
    }

    /// Whether `row_index` is covered by an in-flight range fetch.
    #[must_use]
    pub fn is_row_in_flight(&self, row_index: usize) -> bool {
        self.in_flight_ranges
            .iter()
            .any(|range| range.contains(&row_index))
    }

    /// Number of loaded rows in this entry.
    #[must_use]
    pub fn loaded_len(&self) -> usize {
        self.rows.len()
    }

    /// Known total row count, when the provider supports counting.
    #[must_use]
    pub fn total(&self) -> Option<usize> {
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
        self.in_flight_ranges.len() + self.in_flight_cursors.len()
    }

    fn missing_ranges(&self, demanded: Range<usize>) -> Vec<Range<usize>> {
        let mut missing = Vec::new();
        let mut current_start: Option<usize> = None;

        for idx in demanded.start..demanded.end {
            let covered = self.is_row_loaded(idx) || self.is_row_in_flight(idx);
            match (covered, current_start) {
                (false, None) => current_start = Some(idx),
                (true, Some(start)) => {
                    missing.push(start..idx);
                    current_start = None;
                }
                (false, Some(_)) | (true, None) => {}
            }
        }
        if let Some(start) = current_start {
            missing.push(start..demanded.end);
        }
        missing
    }

    fn clear_in_flight(&mut self, window: &Window) {
        match window {
            Window::Range { offset, len } => {
                let target = *offset..offset.saturating_add(*len);
                if let Some(pos) = self.in_flight_ranges.iter().position(|r| *r == target) {
                    self.in_flight_ranges.remove(pos);
                }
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
            .field("loaded_len", &self.rows.len())
            .field("total", &self.total)
            .field("in_flight_count", &self.in_flight_count())
            .finish_non_exhaustive()
    }
}
