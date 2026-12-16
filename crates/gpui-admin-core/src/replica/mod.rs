//! Resource Replica (R2): normalized immutable record store and windowed query
//! entries keyed by `(filter, sort, search)`.
//!
//! The pinned query-entry contract lives in [`crate::replica::entry`].

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::Arc;

use crate::provider::{DataError, DataProvider, DriftedRow, GetListResult, Resource, Window};

pub mod entry;
pub mod feed;
pub mod freshness;
pub mod invalidation;
pub mod overlay;
pub mod range_set;
pub mod store;

pub(crate) use entry::PositionedInstallItem;
pub use entry::{
    DriftError, EntryObserver, FetchTicket, Generation, InstallItem, InstallOutcome, MemoizedView,
    ObserverId, QueryEntry, QueryKey, RecordSlot, RecordStore,
};
pub use feed::{FeedReconciler, mark_stale_on_connectivity_recovery, mark_stale_on_feed_reconnect};
pub use freshness::{DEFAULT_FRESHNESS_TTL, FreshnessTracker, ObservationGuard, ReadDecision};
pub use invalidation::{
    ChangeEvent, InvalidationDecision, InvalidationReport, apply_coarse_invalidation,
    apply_invalidation, classify_entry, diff_fields,
};
pub use overlay::{
    OverlayEffect, OverlayStack, ProvisionalBand, ProvisionalCreate, ProvisionalId,
    ProvisionalStatus,
};
pub use range_set::RangeSet;

fn positioned_drift<R: Resource>(row: DriftedRow<R>, position: usize) -> PositionedInstallItem<R> {
    let error = match row.field {
        Some(field) => DriftError::on_field(field, row.message),
        None => DriftError::new(row.message),
    };
    PositionedInstallItem::Drift {
        position,
        id: row.id,
        error,
    }
}

/// Positions a provider window inside the exact `0..items + drifted` span.
///
/// Defensive rule for untrusted positions: unique in-span drift positions are
/// honored, decoded records fill the remaining positions in provider order,
/// and out-of-span or duplicate drift rows are moved into the positions still
/// left over. Consequently every emitted position is unique and inside the
/// response span; a malformed provider position can never address another
/// window.
fn positioned_window_rows<R: Resource>(
    id_of: fn(&R::Record) -> R::Id,
    items: Vec<R::Record>,
    drifted: Vec<DriftedRow<R>>,
) -> Vec<PositionedInstallItem<R>> {
    let item_count = items.len();
    let total_len = item_count.saturating_add(drifted.len());
    let mut valid_drifted: BTreeMap<usize, DriftedRow<R>> = BTreeMap::new();
    let mut displaced_drifted = Vec::new();
    for row in drifted {
        if row.position < total_len && !valid_drifted.contains_key(&row.position) {
            valid_drifted.insert(row.position, row);
        } else {
            displaced_drifted.push(row);
        }
    }

    let mut items = items.into_iter();
    let mut displaced_drifted = displaced_drifted.into_iter();
    let mut positioned = Vec::with_capacity(total_len);
    for position in 0..total_len {
        if let Some(row) = valid_drifted.remove(&position) {
            positioned.push(positioned_drift(row, position));
        } else if let Some(record) = items.next() {
            let id = id_of(&record);
            positioned.push(PositionedInstallItem::Record {
                position,
                id,
                record,
            });
        } else if let Some(row) = displaced_drifted.next() {
            positioned.push(positioned_drift(row, position));
        }
    }
    debug_assert_eq!(positioned.len(), total_len);
    positioned
}

/// Resource Replica for a single [`Resource`] (ADR-005).
///
/// Owns the normalized [`RecordStore`], a map of [`QueryEntry`] instances
/// keyed by [`QueryKey`] `(filter, sort, search)`, and the [`ProvisionalBand`]
/// for pending and failed creates.
pub struct Replica<R: Resource> {
    id_of: fn(&R::Record) -> R::Id,
    store: RecordStore<R>,
    entries: HashMap<QueryKey<R>, QueryEntry<R>>,
    provisional_band: ProvisionalBand<R>,
}

impl<R: Resource> Replica<R> {
    /// Creates an empty replica using `id_of` to extract record identities.
    #[must_use]
    pub fn new(id_of: fn(&R::Record) -> R::Id) -> Self {
        Self {
            id_of,
            store: RecordStore::new(),
            entries: HashMap::new(),
            provisional_band: ProvisionalBand::new(),
        }
    }

    /// Read-only access to the provisional band for pending and failed creates.
    #[must_use]
    pub fn provisional_band(&self) -> &ProvisionalBand<R> {
        &self.provisional_band
    }

    /// Mutable access to the provisional band for pending and failed creates.
    pub fn provisional_band_mut(&mut self) -> &mut ProvisionalBand<R> {
        &mut self.provisional_band
    }

    /// Patches the memoized view of `key` in place for `id` (display-only
    /// change) without bumping generation or marking the entry stale.
    pub fn patch_entry_in_place(&mut self, key: &QueryKey<R>, id: &R::Id) -> bool {
        let store = &self.store;
        self.entries
            .get_mut(key)
            .is_some_and(|entry| entry.patch_record_in_place(id, store))
    }

    /// Returns the memoized joined view for `key`, rebuilding it only if a
    /// relevant row changed since the last build.
    pub fn memoized_view(&mut self, key: &QueryKey<R>) -> Option<&MemoizedView<R>> {
        let store = &self.store;
        self.entries
            .get_mut(key)
            .map(|entry| entry.memoized_view(store))
    }

    /// Read-only access to the normalized record store.
    #[must_use]
    pub fn store(&self) -> &RecordStore<R> {
        &self.store
    }

    /// Mutable access to the normalized record store.
    pub fn store_mut(&mut self) -> &mut RecordStore<R> {
        &mut self.store
    }

    /// Looks up an existing query entry by key.
    #[must_use]
    pub fn entry(&self, key: &QueryKey<R>) -> Option<&QueryEntry<R>> {
        self.entries.get(key)
    }

    /// Returns the existing query entry for `key`, creating it if absent.
    pub fn entry_or_insert(&mut self, key: QueryKey<R>) -> &mut QueryEntry<R> {
        self.entries
            .entry(key.clone())
            .or_insert_with(|| QueryEntry::new(key))
    }

    /// Number of distinct query entries currently held by this replica.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Registers an observer on the query entry for `key`, creating the entry
    /// if it does not yet exist.
    pub fn observe_entry(
        &mut self,
        key: QueryKey<R>,
        observer: impl Fn(&RecordStore<R>, &QueryEntry<R>) + Send + Sync + 'static,
    ) -> ObserverId {
        self.entry_or_insert(key).observe(observer)
    }

    /// Plans a window demand on `key`, returning tickets for only the missing,
    /// non-in-flight slices.
    pub fn plan_demand(&mut self, key: QueryKey<R>, window: Window) -> Vec<FetchTicket<R>> {
        self.entry_or_insert(key).demand_window(window)
    }

    /// Extracts the record identity using the replica's configured extractor.
    #[must_use]
    pub fn id_of(&self, record: &R::Record) -> R::Id {
        (self.id_of)(record)
    }

    /// Mutable lookup of an existing query entry by key.
    #[must_use]
    pub fn entry_mut(&mut self, key: &QueryKey<R>) -> Option<&mut QueryEntry<R>> {
        self.entries.get_mut(key)
    }

    /// Iterates over all query entries in this replica.
    pub fn entries(&self) -> impl Iterator<Item = (&QueryKey<R>, &QueryEntry<R>)> {
        self.entries.iter()
    }

    /// Mutable iterator over all query entries in this replica.
    pub fn entries_mut(&mut self) -> impl Iterator<Item = (&QueryKey<R>, &mut QueryEntry<R>)> {
        self.entries.iter_mut()
    }

    /// Removes a query entry by key (used by eviction sweeps).
    ///
    /// Leaves the normalized [`RecordStore`] untouched.
    pub fn remove_entry(&mut self, key: &QueryKey<R>) -> Option<QueryEntry<R>> {
        self.entries.remove(key)
    }

    /// Marks the query entry for `key` stale, bumps its generation, and drops
    /// its in-flight task handles.
    pub fn invalidate_entry(&mut self, key: &QueryKey<R>) -> Option<Generation> {
        self.entries.get_mut(key).map(QueryEntry::invalidate)
    }

    /// Marks every query entry in this replica stale, bumping each entry's
    /// generation and dropping its in-flight task handles.
    pub fn invalidate_all(&mut self) {
        for entry in self.entries.values_mut() {
            entry.invalidate();
        }
    }

    /// Enables or disables per-frame notification coalescing on every current
    /// query entry.
    pub fn set_coalesce_notifications(&mut self, enabled: bool) {
        for entry in self.entries.values_mut() {
            entry.set_coalesce_notifications(enabled);
        }
    }

    /// Flushes coalesced per-frame notifications across all query entries,
    /// returning the number of entries that notified observers.
    pub fn flush_frame_notifications(&mut self) -> usize {
        let store = &self.store;
        let mut flushed = 0;
        for entry in self.entries.values_mut() {
            if entry.flush_notifications(store) {
                flushed += 1;
            }
        }
        flushed
    }

    /// Completes a planned fetch ticket: checks generation, installs records
    /// into the store before updating the entry, and notifies observers.
    ///
    /// If the ticket carries a stale generation (the entry was invalidated
    /// while the fetch was in flight), the response is discarded and `Ok(0)`
    /// is returned.
    pub fn complete_fetch(
        &mut self,
        ticket: &FetchTicket<R>,
        result: Result<GetListResult<R>, DataError>,
    ) -> Result<usize, DataError> {
        let id_of = self.id_of;
        match result {
            Ok(list) => {
                let items = positioned_window_rows(id_of, list.items, list.drifted);
                let entry = self
                    .entries
                    .entry(ticket.key().clone())
                    .or_insert_with(|| QueryEntry::new(ticket.key().clone()));
                match entry.install_positioned_window_for_generation(
                    &mut self.store,
                    ticket.generation(),
                    ticket.window(),
                    items,
                    list.total.map(|t| t as u64),
                    list.next,
                ) {
                    InstallOutcome::Installed { count, .. } => Ok(count),
                    InstallOutcome::StaleDiscarded { .. } => Ok(0),
                }
            }
            Err(err) => {
                if let Some(entry) = self.entries.get_mut(ticket.key()) {
                    entry.cancel_in_flight_for_generation(ticket.generation(), ticket.window());
                }
                Err(err)
            }
        }
    }

    /// Completes a planned fetch where individual records may have failed
    /// decoding/validation with contained per-record [`DriftError`]s.
    pub fn complete_fetch_with_drift(
        &mut self,
        ticket: &FetchTicket<R>,
        items: Vec<InstallItem<R>>,
        total: Option<usize>,
        next: Option<crate::provider::OpaqueCursor>,
    ) {
        let entry = self
            .entries
            .entry(ticket.key().clone())
            .or_insert_with(|| QueryEntry::new(ticket.key().clone()));
        let _ = entry.install_window_for_generation(
            &mut self.store,
            ticket.generation(),
            ticket.window(),
            items,
            total.map(|t| t as u64),
            next,
        );
    }

    /// Demands `window` for `key`, fetches any missing slices through
    /// `provider`, installs them, and notifies observers.
    ///
    /// Returns the number of provider `get_list` calls issued.
    pub async fn fetch_window<P: DataProvider>(
        &mut self,
        key: QueryKey<R>,
        window: Window,
        provider: &P,
    ) -> Result<usize, DataError> {
        let tickets = self.plan_demand(key, window);
        let mut issued = 0;
        for ticket in tickets {
            issued += 1;
            let result = provider.get_list(ticket.params()).await;
            self.complete_fetch(&ticket, result)?;
        }
        Ok(issued)
    }

    /// Reads the effective record slot (staged overlay if present, else server
    /// truth) for `id`.
    #[must_use]
    pub fn get(&self, id: &R::Id) -> Option<RecordSlot<R>> {
        self.store.get(id)
    }

    /// Reads the canonical server truth slot for `id`.
    #[must_use]
    pub fn get_truth(&self, id: &R::Id) -> Option<&RecordSlot<R>> {
        self.store.get_truth(id)
    }

    /// Stages an optimistic overlay for `id` and notifies all entries so list
    /// views reflect the change within one frame (NFC-03).
    pub fn stage_overlay(&mut self, id: R::Id, record: R::Record) -> Arc<R::Record> {
        let arc = self.store.stage_overlay(id, record);
        self.notify_all_entries();
        arc
    }

    /// Clears a staged overlay for `id` (subtraction rollback / undo) and
    /// notifies all entries so server truth is visibly restored.
    pub fn clear_overlay(&mut self, id: &R::Id) -> Option<Arc<R::Record>> {
        let removed = self.store.clear_overlay(id);
        self.notify_all_entries();
        removed
    }

    /// Installs confirmed canonical server truth for `id`, clears any staged
    /// overlay for `id`, and notifies all entries.
    pub fn confirm_record(&mut self, id: R::Id, record: R::Record) -> Arc<R::Record> {
        self.store.clear_overlay(&id);
        let arc = self.store.install_record(id, record);
        self.notify_all_entries();
        arc
    }

    /// Stages an optimistic delete overlay for `id` (hides record on read)
    /// without mutating canonical server truth.
    pub fn stage_delete_overlay(&mut self, id: R::Id) -> bool {
        let staged = self.store.stage_delete_overlay(id);
        self.notify_all_entries();
        staged
    }

    /// Clears a staged delete overlay for `id` (subtraction rollback / undo),
    /// restoring server truth visibly.
    pub fn clear_delete_overlay(&mut self, id: &R::Id) -> bool {
        let cleared = self.store.clear_delete_overlay(id);
        self.notify_all_entries();
        cleared
    }

    /// Confirms a deletion for `id`: clears any overlays, removes canonical
    /// truth, invalidates all query entries (membership changed), and notifies.
    pub fn confirm_delete(&mut self, id: &R::Id) -> Option<RecordSlot<R>> {
        self.store.clear_overlay(id);
        self.store.clear_delete_overlay(id);
        let removed = self.store.remove_truth(id);
        self.invalidate_all();
        self.notify_all_entries();
        removed
    }

    /// Restores the effective overlay on `store` for `id` from `top`, or clears
    /// all overlays for `id` when `top` is `None`, and notifies entries.
    pub fn sync_overlay_effect(&mut self, id: &R::Id, top: Option<OverlayEffect<R>>) {
        match top {
            Some(OverlayEffect::Update(arc)) => {
                self.store.clear_delete_overlay(id);
                self.store.stage_overlay_arc(id.clone(), arc);
            }
            Some(OverlayEffect::Delete) => {
                self.store.stage_delete_overlay(id.clone());
            }
            None => {
                self.store.clear_overlay(id);
                self.store.clear_delete_overlay(id);
            }
        }
        self.notify_all_entries();
    }

    /// Notifies all registered query entries (honoring per-frame coalescing).
    pub fn notify_all_entries(&mut self) {
        let store = &self.store;
        for entry in self.entries.values_mut() {
            entry.emit_or_queue_notification(store);
        }
    }
}

impl<R: Resource> fmt::Debug for Replica<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Replica")
            .field("resource", &R::KEY)
            .field("store", &self.store)
            .field("entry_count", &self.entries.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod minimal {
    use std::future::Future;
    use std::pin::pin;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};

    use super::*;
    use crate::provider::{
        BulkResult, Capabilities, DataError, DataProvider, DriftedRow, FieldIdent, FilterOp,
        FilterValue, GetListParams, GetListResult, MutationError, PaginationMode, Query, Resource,
        SortDir, UpdatePatch, Window,
    };

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
                return output;
            }
            std::thread::yield_now();
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct Item {
        id: u64,
        name: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

    struct StubProvider {
        rows: Vec<Item>,
        fetches: Mutex<Vec<(Option<String>, Window)>>,
    }

    impl StubProvider {
        fn with_count(n: u64) -> Self {
            let rows = (0..n)
                .map(|id| Item {
                    id,
                    name: format!("item-{id}"),
                })
                .collect();
            Self {
                rows,
                fetches: Mutex::new(Vec::new()),
            }
        }

        fn recorded_fetches(&self) -> Vec<(Option<String>, Window)> {
            self.fetches.lock().expect("lock").clone()
        }
    }

    impl DataProvider for StubProvider {
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                pagination: PaginationMode::RandomAccess,
                counting: true,
                search: true,
                ..Capabilities::minimal()
            }
        }

        fn get_list<R: Resource>(
            &self,
            params: GetListParams<R>,
        ) -> impl Future<Output = Result<GetListResult<R>, DataError>> + Send {
            assert_eq!(R::KEY, Items::KEY);
            self.fetches
                .lock()
                .expect("lock")
                .push((params.query.search.clone(), params.window.clone()));
            let filtered: Vec<Item> = match &params.query.search {
                Some(term) => self
                    .rows
                    .iter()
                    .filter(|r| r.name.contains(term.as_str()))
                    .cloned()
                    .collect(),
                None => self.rows.clone(),
            };
            let total = filtered.len();
            let slice: Vec<Item> = match params.window {
                Window::Range { offset, len } => {
                    filtered.into_iter().skip(offset).take(len).collect()
                }
                Window::Cursor { len, .. } => filtered.into_iter().take(len).collect(),
            };
            let items: Vec<R::Record> = slice
                .into_iter()
                .map(|item| {
                    let json = serde_json::to_value(item).expect("serialize");
                    serde_json::from_value(json).expect("deserialize")
                })
                .collect();
            std::future::ready(Ok(GetListResult {
                items,
                total: Some(total),
                next: None,
                drifted: Vec::new(),
            }))
        }

        fn get_one<R: Resource>(
            &self,
            _id: R::Id,
        ) -> impl Future<Output = Result<R::Record, DataError>> + Send {
            std::future::ready(Err(DataError::NotFound))
        }

        fn get_many<R: Resource>(
            &self,
            _ids: &[R::Id],
        ) -> impl Future<Output = Result<Vec<R::Record>, DataError>> + Send {
            std::future::ready(Ok(Vec::new()))
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn create<R: Resource>(
            &self,
            _payload: &R::CreatePayload,
        ) -> Result<R::Record, MutationError<R>> {
            Err(DataError::unsupported("create").into())
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn update<R: Resource>(
            &self,
            _id: R::Id,
            _patch: &UpdatePatch<R>,
            _previous: &R::Record,
        ) -> Result<R::Record, MutationError<R>> {
            Err(DataError::unsupported("update").into())
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn delete<R: Resource>(
            &self,
            _id: R::Id,
            _previous: &R::Record,
        ) -> Result<(), MutationError<R>> {
            Err(DataError::unsupported("delete").into())
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn create_many<R: Resource>(
            &self,
            _payloads: &[R::CreatePayload],
        ) -> Result<BulkResult<R, R::Record>, MutationError<R>> {
            Err(DataError::unsupported("create_many").into())
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn update_many<R: Resource>(
            &self,
            _ids: &[R::Id],
            _patch: &UpdatePatch<R>,
        ) -> Result<BulkResult<R, ()>, MutationError<R>> {
            Err(DataError::unsupported("update_many").into())
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn delete_many<R: Resource>(
            &self,
            _ids: &[R::Id],
        ) -> Result<BulkResult<R, ()>, MutationError<R>> {
            Err(DataError::unsupported("delete_many").into())
        }
    }

    #[test]
    fn missing_range_issues_single_fetch_and_notifies_after_install() {
        let provider = StubProvider::with_count(300);
        let mut replica = Replica::<Items>::new(|item| item.id);
        let key = QueryKey::from_query(&Query::new());

        // Warm 0..50 first.
        let initial = block_on(replica.fetch_window(
            key.clone(),
            Window::Range { offset: 0, len: 50 },
            &provider,
        ))
        .expect("initial fetch");
        assert_eq!(initial, 1);

        let notifications = Arc::new(AtomicUsize::new(0));
        let saw_installed_in_observer = Arc::new(AtomicBool::new(false));
        let n_ref = Arc::clone(&notifications);
        let s_ref = Arc::clone(&saw_installed_in_observer);
        replica.observe_entry(key.clone(), move |store, entry| {
            n_ref.fetch_add(1, Ordering::SeqCst);
            let row_200 = entry.row(200, store).and_then(Result::ok);
            let row_249 = entry.row(249, store).and_then(Result::ok);
            if row_200.as_deref().map(|r| r.id) == Some(200)
                && row_249.as_deref().map(|r| r.id) == Some(249)
            {
                s_ref.store(true, Ordering::SeqCst);
            }
        });

        // Demand 200..250 -> exactly one window fetch for the missing range.
        let issued = block_on(replica.fetch_window(
            key.clone(),
            Window::Range {
                offset: 200,
                len: 50,
            },
            &provider,
        ))
        .expect("second fetch");
        assert_eq!(issued, 1);
        assert_eq!(notifications.load(Ordering::SeqCst), 1);
        assert!(
            saw_installed_in_observer.load(Ordering::SeqCst),
            "records must be installed in store before observer notification"
        );

        let fetches = provider.recorded_fetches();
        assert_eq!(fetches.len(), 2);
        assert_eq!(
            fetches[1].1,
            Window::Range {
                offset: 200,
                len: 50
            }
        );

        // Re-demanding an already loaded range issues zero fetches.
        let duplicate = block_on(replica.fetch_window(
            key,
            Window::Range {
                offset: 200,
                len: 50,
            },
            &provider,
        ))
        .expect("loaded range");
        assert_eq!(duplicate, 0);
        assert_eq!(provider.recorded_fetches().len(), 2);
    }

    #[test]
    fn in_flight_range_demand_is_deduplicated() {
        let provider = StubProvider::with_count(300);
        let mut replica = Replica::<Items>::new(|item| item.id);
        let key = QueryKey::from_query(&Query::new());

        let first = replica.plan_demand(
            key.clone(),
            Window::Range {
                offset: 200,
                len: 50,
            },
        );
        assert_eq!(first.len(), 1);
        assert_eq!(
            first[0].window(),
            &Window::Range {
                offset: 200,
                len: 50
            }
        );

        // Demanding the same or overlapping range while in-flight issues no fetch.
        let second = replica.plan_demand(
            key.clone(),
            Window::Range {
                offset: 200,
                len: 50,
            },
        );
        assert!(second.is_empty());

        let overlapping = replica.plan_demand(
            key.clone(),
            Window::Range {
                offset: 210,
                len: 30,
            },
        );
        assert!(overlapping.is_empty());

        // Rows are not marked loaded before the fetch installs.
        assert!(!replica.entry(&key).expect("entry").is_row_loaded(200));

        // Complete the in-flight ticket.
        let result = block_on(provider.get_list(first[0].params()));
        replica.complete_fetch(&first[0], result).expect("complete");
        assert!(replica.entry(&key).expect("entry").is_row_loaded(200));
        assert_eq!(replica.entry(&key).expect("entry").in_flight_count(), 0);
    }

    #[test]
    fn distinct_search_terms_with_same_filter_and_sort_are_distinct_entries() {
        let provider = StubProvider::with_count(30);
        let mut replica = Replica::<Items>::new(|item| item.id);

        let base = Query::<Items>::new()
            .filter(ItemField::Id, FilterOp::Gte, FilterValue::I64(0))
            .sort_by(ItemField::Name, SortDir::Asc);

        let key_none = QueryKey::from_query(&base);
        let key_a = QueryKey::from_query(&base.clone().search("item-1"));
        let key_b = QueryKey::from_query(&base.search("item-2"));

        assert_ne!(key_none, key_a);
        assert_ne!(key_a, key_b);

        block_on(replica.fetch_window(
            key_a.clone(),
            Window::Range { offset: 0, len: 5 },
            &provider,
        ))
        .expect("fetch a");
        block_on(replica.fetch_window(
            key_b.clone(),
            Window::Range { offset: 0, len: 3 },
            &provider,
        ))
        .expect("fetch b");

        assert_eq!(replica.entry_count(), 2);
        let entry_a = replica.entry(&key_a).expect("entry a");
        let entry_b = replica.entry(&key_b).expect("entry b");
        assert_eq!(entry_a.loaded_len(), 5);
        assert_eq!(entry_b.loaded_len(), 3);

        // Each entry has its own window pointing at different records.
        let first_a = entry_a.row(0, replica.store()).expect("row 0").expect("ok");
        let first_b = entry_b.row(0, replica.store()).expect("row 0").expect("ok");
        assert_eq!(first_a.name, "item-1");
        assert_eq!(first_b.name, "item-2");
    }

    #[test]
    fn per_record_drift_is_contained_and_sibling_records_stay_usable() {
        let mut replica = Replica::<Items>::new(|item| item.id);
        let key = QueryKey::from_query(&Query::new());
        let tickets = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 3 });
        assert_eq!(tickets.len(), 1);

        replica.complete_fetch_with_drift(
            &tickets[0],
            vec![
                (
                    1,
                    Ok(Item {
                        id: 1,
                        name: "alpha".to_owned(),
                    }),
                ),
                (2, Err(DriftError::on_field("name", "invalid utf-8"))),
                (
                    3,
                    Ok(Item {
                        id: 3,
                        name: "gamma".to_owned(),
                    }),
                ),
            ],
            Some(3),
            None,
        );

        let entry = replica.entry(&key).expect("entry");
        let row0 = entry.row(0, replica.store()).expect("row 0").expect("ok");
        let row1 = entry
            .row(1, replica.store())
            .expect("row 1")
            .expect_err("drift");
        let row2 = entry.row(2, replica.store()).expect("row 2").expect("ok");

        assert_eq!(row0.name, "alpha");
        assert_eq!(row1.field(), Some("name"));
        assert_eq!(row1.message(), "invalid utf-8");
        assert_eq!(row2.name, "gamma");
    }

    #[test]
    fn complete_fetch_interleaves_drifted_rows_at_exact_window_positions() {
        let mut replica = Replica::<Items>::new(|item| item.id);
        let key = QueryKey::from_query(&Query::new());
        let tickets = replica.plan_demand(key.clone(), Window::Range { offset: 5, len: 4 });
        assert_eq!(tickets.len(), 1);
        let observer_saw_drift = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&observer_saw_drift);
        replica.observe_entry(key.clone(), move |store, entry| {
            if matches!(entry.row(7, store), Some(Err(_))) {
                seen.store(true, Ordering::SeqCst);
            }
        });
        let result = GetListResult {
            items: vec![
                Item {
                    id: 10,
                    name: "left".to_owned(),
                },
                Item {
                    id: 13,
                    name: "right".to_owned(),
                },
            ],
            total: Some(4),
            next: None,
            drifted: vec![
                DriftedRow {
                    position: 1,
                    id: Some(11),
                    field: Some("name"),
                    message: "identified decode failure".to_owned(),
                },
                DriftedRow {
                    position: 2,
                    id: None,
                    field: None,
                    message: "unidentified decode failure".to_owned(),
                },
            ],
        };

        let installed = replica
            .complete_fetch(&tickets[0], Ok(result))
            .expect("install");
        assert_eq!(installed, 4);
        assert!(observer_saw_drift.load(Ordering::SeqCst));

        {
            let entry = replica.entry(&key).expect("entry");
            assert_eq!(entry.row_id(6), Some(&11));
            assert_eq!(entry.row_id(7), None);
            assert_eq!(
                entry
                    .row(5, replica.store())
                    .and_then(Result::ok)
                    .map(|row| row.id),
                Some(10)
            );
            let identified = entry
                .row(6, replica.store())
                .and_then(Result::err)
                .expect("identified drift");
            assert_eq!(identified.field(), Some("name"));
            assert_eq!(identified.message(), "identified decode failure");
            let positional = entry
                .row(7, replica.store())
                .and_then(Result::err)
                .expect("positional drift");
            assert_eq!(positional.field(), None);
            assert_eq!(positional.message(), "unidentified decode failure");
            assert_eq!(
                entry
                    .row(8, replica.store())
                    .and_then(Result::ok)
                    .map(|row| row.id),
                Some(13)
            );
        }
        assert_eq!(replica.store().len(), 3);

        let view = replica.memoized_view(&key).expect("view");
        let indices: Vec<usize> = view.iter().map(|(index, _)| index).collect();
        assert_eq!(indices, vec![5, 6, 7, 8]);
        assert!(matches!(view.get(6), Some(Err(_))));
        assert!(matches!(view.get(7), Some(Err(_))));
    }

    #[test]
    fn out_of_window_drifted_position_cannot_overwrite_another_window() {
        let mut replica = Replica::<Items>::new(|item| item.id);
        let key = QueryKey::from_query(&Query::new());

        let first = replica.plan_demand(
            key.clone(),
            Window::Range {
                offset: 1_000,
                len: 1,
            },
        );
        assert_eq!(first.len(), 1);
        replica
            .complete_fetch(
                &first[0],
                Ok(GetListResult {
                    items: vec![Item {
                        id: 999,
                        name: "previously loaded".to_owned(),
                    }],
                    total: Some(1_001),
                    next: None,
                    drifted: Vec::new(),
                }),
            )
            .expect("install first window");
        assert_eq!(
            replica.entry(&key).expect("entry").row_id(1_000),
            Some(&999)
        );

        let second = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 3 });
        assert_eq!(second.len(), 1);
        let installed = replica
            .complete_fetch(
                &second[0],
                Ok(GetListResult {
                    items: vec![
                        Item {
                            id: 10,
                            name: "left".to_owned(),
                        },
                        Item {
                            id: 11,
                            name: "right".to_owned(),
                        },
                    ],
                    total: Some(1_001),
                    next: None,
                    drifted: vec![DriftedRow {
                        position: 1_000,
                        id: Some(12),
                        field: Some("name"),
                        message: "out-of-window decode failure".to_owned(),
                    }],
                }),
            )
            .expect("install malformed second window");
        assert_eq!(installed, 3);

        let entry = replica.entry(&key).expect("entry");
        assert_eq!(entry.row_id(0), Some(&10));
        assert_eq!(entry.row_id(1), Some(&11));
        assert_eq!(entry.row_id(2), Some(&12));
        assert_eq!(
            entry.row_id(1_000),
            Some(&999),
            "the out-of-window position must not replace the other window's row"
        );
        assert!(
            entry
                .row(1_000, replica.store())
                .and_then(Result::ok)
                .is_some_and(|row| row.name == "previously loaded")
        );
        assert!(!entry.is_row_loaded(3));
    }
}
