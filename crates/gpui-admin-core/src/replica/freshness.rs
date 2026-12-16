//! Freshness policy, RAII observation guards, suspend-safe wall-clock
//! revalidation, and eviction sweeps (GA-D005, ADR-005).
//!
//! Implements the 2×2 freshness/observation policy:
//! - Fresh (observed or unobserved) → serve immediately.
//! - Stale + observed → serve stale immediately and trigger one background
//!   refetch.
//! - Stale + unobserved → evict the query entry on the low-frequency sweep
//!   while leaving the normalized [`RecordStore`](crate::replica::RecordStore)
//!   untouched.
//!
//! Observation counting is framework-owned bookkeeping via RAII
//! [`ObservationGuard`]s (`Drop` atomically decrements the observer count).
//! Freshness uses wall-clock [`SystemTime`] so OS suspend/sleep advances the
//! clock and activation revalidates expired entries safely.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use crate::provider::Resource;
use crate::replica::Replica;
use crate::replica::entry::QueryKey;

/// Default freshness TTL for query entries.
pub const DEFAULT_FRESHNESS_TTL: Duration = Duration::from_secs(30);

/// RAII observation guard for a query entry (GA-D005).
///
/// Holding this guard marks the entry observed; dropping it atomically
/// decrements the entry's observation count without requiring substrate
/// observer introspection.
pub struct ObservationGuard {
    count: Arc<AtomicUsize>,
}

impl ObservationGuard {
    fn new(count: Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::AcqRel);
        Self { count }
    }

    /// Current live observation count on the guarded entry (including this guard).
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.count.load(Ordering::Acquire)
    }
}

impl Drop for ObservationGuard {
    fn drop(&mut self) {
        self.count.fetch_sub(1, Ordering::AcqRel);
    }
}

impl fmt::Debug for ObservationGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObservationGuard")
            .field("active_count", &self.active_count())
            .finish()
    }
}

/// 2×2 read policy decision for a query entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReadDecision {
    /// Entry is fresh; serve immediately without refetching.
    ServeFresh,
    /// Entry is stale and observed; serve stale rows immediately and issue a
    /// background refetch.
    ServeStaleAndRefetch,
    /// Entry is stale and observed, and a background refetch is already in
    /// flight; serve stale rows without issuing a duplicate refetch.
    ServeStaleRefetchInFlight,
    /// Entry is stale and unobserved; eligible for eviction on sweep.
    StaleUnobserved,
}

struct EntryFreshness {
    fetched_at: Option<SystemTime>,
    observers: Arc<AtomicUsize>,
    refetch_in_flight: bool,
}

impl EntryFreshness {
    fn new() -> Self {
        Self {
            fetched_at: None,
            observers: Arc::new(AtomicUsize::new(0)),
            refetch_in_flight: false,
        }
    }

    fn observer_count(&self) -> usize {
        self.observers.load(Ordering::Acquire)
    }

    fn is_expired(&self, now: SystemTime, ttl: Duration) -> bool {
        let Some(fetched_at) = self.fetched_at else {
            return true;
        };
        match now.duration_since(fetched_at) {
            Ok(elapsed) => elapsed >= ttl,
            // Wall clock moved backwards (e.g. NTP step or suspend skew):
            // treat as stale so we revalidate safely.
            Err(_) => true,
        }
    }
}

/// Tracks wall-clock freshness, RAII observation guards, suspend-safe
/// activation revalidation, and stale-unobserved eviction sweeps for a
/// [`Replica`].
pub struct FreshnessTracker<R: Resource> {
    ttl: Duration,
    entries: HashMap<QueryKey<R>, EntryFreshness>,
}

impl<R: Resource> FreshnessTracker<R> {
    /// Creates a freshness tracker with the given `ttl`.
    #[must_use]
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            entries: HashMap::new(),
        }
    }

    /// Configured freshness TTL.
    #[must_use]
    pub const fn ttl(&self) -> Duration {
        self.ttl
    }

    /// Acquires an RAII [`ObservationGuard`] for `key`.
    ///
    /// Dropping the returned guard automatically decrements the observation
    /// count for `key`.
    #[must_use]
    pub fn observe(&mut self, key: &QueryKey<R>) -> ObservationGuard {
        let meta = self
            .entries
            .entry(key.clone())
            .or_insert_with(EntryFreshness::new);
        ObservationGuard::new(Arc::clone(&meta.observers))
    }

    /// Number of currently live [`ObservationGuard`]s for `key`.
    #[must_use]
    pub fn observer_count(&self, key: &QueryKey<R>) -> usize {
        self.entries
            .get(key)
            .map_or(0, EntryFreshness::observer_count)
    }

    /// Whether `key` currently has at least one live [`ObservationGuard`].
    #[must_use]
    pub fn is_observed(&self, key: &QueryKey<R>) -> bool {
        self.observer_count(key) > 0
    }

    /// Records a successful fresh fetch at wall-clock timestamp `now`, clearing
    /// any in-flight background refetch marker.
    pub fn record_fetched(&mut self, key: &QueryKey<R>, now: SystemTime) {
        let meta = self
            .entries
            .entry(key.clone())
            .or_insert_with(EntryFreshness::new);
        meta.fetched_at = Some(now);
        meta.refetch_in_flight = false;
    }

    /// Wall-clock timestamp of the last successful fetch for `key`, if any.
    #[must_use]
    pub fn fetched_at(&self, key: &QueryKey<R>) -> Option<SystemTime> {
        self.entries.get(key).and_then(|m| m.fetched_at)
    }

    /// Whether `key` is currently stale (either explicitly invalidated on
    /// `replica` or past `ttl` at wall-clock `now`).
    #[must_use]
    pub fn is_stale(&self, replica: &Replica<R>, key: &QueryKey<R>, now: SystemTime) -> bool {
        let entry_marked_stale = replica
            .entry(key)
            .is_some_and(super::entry::QueryEntry::is_stale);
        if entry_marked_stale {
            return true;
        }
        self.entries
            .get(key)
            .is_none_or(|meta| meta.is_expired(now, self.ttl))
    }

    /// Evaluates the 2×2 freshness policy when reading `key` at wall-clock `now`.
    ///
    /// When the decision is [`ReadDecision::ServeStaleAndRefetch`], this method
    /// marks a background refetch as in flight so subsequent reads before
    /// completion see [`ReadDecision::ServeStaleRefetchInFlight`] and do not
    /// issue duplicate background refetches.
    pub fn evaluate_read(
        &mut self,
        replica: &Replica<R>,
        key: &QueryKey<R>,
        now: SystemTime,
    ) -> ReadDecision {
        let stale = self.is_stale(replica, key, now);
        if !stale {
            return ReadDecision::ServeFresh;
        }

        let Some(meta) = self.entries.get_mut(key) else {
            return ReadDecision::StaleUnobserved;
        };

        if meta.observer_count() == 0 {
            return ReadDecision::StaleUnobserved;
        }

        if meta.refetch_in_flight {
            ReadDecision::ServeStaleRefetchInFlight
        } else {
            meta.refetch_in_flight = true;
            ReadDecision::ServeStaleAndRefetch
        }
    }

    /// Clears the background-refetch-in-flight flag for `key` (for example on a
    /// failed background refetch).
    pub fn clear_refetch_in_flight(&mut self, key: &QueryKey<R>) {
        if let Some(meta) = self.entries.get_mut(key) {
            meta.refetch_in_flight = false;
        }
    }

    /// Suspend-safe activation revalidation (GA-D005): checks every query entry
    /// in `replica` against wall-clock `now`.
    ///
    /// Any observed entry whose wall-clock age exceeds `ttl` (or whose clock
    /// moved backwards) is invalidated on `replica` and returned for immediate
    /// background refetch.
    pub fn revalidate_on_activation(
        &mut self,
        replica: &mut Replica<R>,
        now: SystemTime,
    ) -> Vec<QueryKey<R>> {
        let stale_observed: Vec<QueryKey<R>> = replica
            .entries()
            .filter(|(key, _)| self.is_observed(key) && self.is_stale(replica, key, now))
            .map(|(key, _)| key.clone())
            .collect();

        for key in &stale_observed {
            replica.invalidate_entry(key);
            if let Some(meta) = self.entries.get_mut(key) {
                meta.refetch_in_flight = true;
            }
        }
        stale_observed
    }

    /// Returns all currently observed query keys present in `replica`.
    #[must_use]
    pub fn observed_keys(&self, replica: &Replica<R>) -> Vec<QueryKey<R>> {
        replica
            .entries()
            .filter(|(key, _)| self.is_observed(key))
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Low-frequency eviction sweep: removes every query entry in `replica`
    /// that is both stale (explicitly invalidated or TTL-expired at `now`) and
    /// unobserved (`observer_count == 0`).
    ///
    /// Leaves `replica.store()` (the normalized record store) untouched.
    pub fn sweep(&mut self, replica: &mut Replica<R>, now: SystemTime) -> Vec<QueryKey<R>> {
        let evictable: Vec<QueryKey<R>> = replica
            .entries()
            .filter(|(key, _)| !self.is_observed(key) && self.is_stale(replica, key, now))
            .map(|(key, _)| key.clone())
            .collect();

        for key in &evictable {
            replica.remove_entry(key);
            // Only remove metadata if no guard was concurrently acquired.
            if self
                .entries
                .get(key)
                .is_some_and(|m| m.observer_count() == 0)
            {
                self.entries.remove(key);
            }
        }

        evictable
    }
}

impl<R: Resource> Default for FreshnessTracker<R> {
    fn default() -> Self {
        Self::new(DEFAULT_FRESHNESS_TTL)
    }
}

impl<R: Resource> fmt::Debug for FreshnessTracker<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FreshnessTracker")
            .field("resource", &R::KEY)
            .field("ttl", &self.ttl)
            .field("tracked_entries", &self.entries.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{FieldIdent, GetListResult, Query, Window};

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

    fn t(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn seed_entry(replica: &mut Replica<Items>, key: &QueryKey<Items>) {
        let tickets = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 1 });
        replica
            .complete_fetch(
                &tickets[0],
                Ok(GetListResult {
                    items: vec![Item {
                        id: 1,
                        name: "alpha".to_owned(),
                    }],
                    total: Some(1),
                    next: None,
                    drifted: Vec::new(),
                }),
            )
            .expect("install");
    }

    #[test]
    fn stale_observed_entry_serves_immediately_and_issues_single_background_refetch() {
        let mut replica = Replica::<Items>::new(|i| i.id);
        let key = QueryKey::from_query(&Query::new());
        seed_entry(&mut replica, &key);

        let mut tracker = FreshnessTracker::<Items>::new(Duration::from_secs(30));
        let guard = tracker.observe(&key);
        tracker.record_fetched(&key, t(100));

        // Fresh read -> ServeFresh.
        assert_eq!(
            tracker.evaluate_read(&replica, &key, t(110)),
            ReadDecision::ServeFresh
        );

        // Stale after TTL -> ServeStaleAndRefetch once, then deduped.
        assert_eq!(
            tracker.evaluate_read(&replica, &key, t(131)),
            ReadDecision::ServeStaleAndRefetch
        );
        assert_eq!(
            tracker.evaluate_read(&replica, &key, t(132)),
            ReadDecision::ServeStaleRefetchInFlight
        );
        // Stale row is still immediately readable from replica.
        assert_eq!(
            replica
                .entry(&key)
                .expect("entry")
                .row(0, replica.store())
                .expect("row")
                .expect("ok")
                .name,
            "alpha"
        );
        drop(guard);
    }

    #[test]
    fn stale_unobserved_entry_evicts_on_sweep_leaving_record_store_untouched() {
        let mut replica = Replica::<Items>::new(|i| i.id);
        let key = QueryKey::from_query(&Query::new());
        seed_entry(&mut replica, &key);

        let mut tracker = FreshnessTracker::<Items>::new(Duration::from_secs(30));
        let guard = tracker.observe(&key);
        tracker.record_fetched(&key, t(100));

        // While observed, even if stale, sweep must NOT evict.
        assert_eq!(tracker.sweep(&mut replica, t(200)).len(), 0);
        assert_eq!(replica.entry_count(), 1);

        // Drop last guard -> RAII decrement -> sweep evicts entry, store intact!
        drop(guard);
        assert_eq!(tracker.observer_count(&key), 0);
        let evicted = tracker.sweep(&mut replica, t(200));
        assert_eq!(evicted, vec![key.clone()]);
        assert!(replica.entry(&key).is_none());
        // RecordStore is completely untouched.
        assert_eq!(replica.store().len(), 1);
        assert_eq!(replica.get(&1).expect("record").expect("ok").name, "alpha");
    }

    #[test]
    fn suspend_safe_activation_revalidates_observed_entries_after_wall_clock_jump() {
        let mut replica = Replica::<Items>::new(|i| i.id);
        let key = QueryKey::from_query(&Query::new());
        seed_entry(&mut replica, &key);

        let mut tracker = FreshnessTracker::<Items>::new(Duration::from_secs(60));
        let _guard = tracker.observe(&key);
        tracker.record_fetched(&key, t(1_000));

        // Within TTL: activation does not invalidate.
        assert_eq!(
            tracker
                .revalidate_on_activation(&mut replica, t(1_030))
                .len(),
            0
        );
        assert!(!replica.entry(&key).expect("entry").is_stale());

        // OS suspend for 1 hour -> wall-clock jumps to t(4_600).
        let to_refetch = tracker.revalidate_on_activation(&mut replica, t(4_600));
        assert_eq!(to_refetch, vec![key.clone()]);
        assert!(replica.entry(&key).expect("entry").is_stale());

        // Clock moving backwards also revalidates safely.
        tracker.record_fetched(&key, t(5_000));
        let backward = tracker.revalidate_on_activation(&mut replica, t(4_900));
        assert_eq!(backward, vec![key]);
    }
}
