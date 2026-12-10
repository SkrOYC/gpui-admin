//! Per-record FIFO dispatch queue for the Mutation Coordinator (ADR-005, R3).
//!
//! Guarantees that at most one mutation per record identity is in flight at any
//! time: a second due mutation targeting the same record awaits the first's
//! settlement before being dispatched to the provider.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

use crate::mutation::MutationId;

/// Per-record FIFO coordinator ensuring strict sequential dispatch per record.
#[derive(Debug)]
pub struct PerRecordFifo<K: Eq + Hash> {
    in_flight: HashMap<K, MutationId>,
    queued: HashMap<K, VecDeque<MutationId>>,
}

impl<K: Eq + Hash + Clone> PerRecordFifo<K> {
    /// Creates an empty per-record FIFO queue.
    #[must_use]
    pub fn new() -> Self {
        Self {
            in_flight: HashMap::new(),
            queued: HashMap::new(),
        }
    }

    /// Requests dispatch permission for `(record_key, mutation_id)`.
    ///
    /// Returns `true` if `record_key` had no in-flight mutation and
    /// `mutation_id` is now the active in-flight mutation for `record_key`.
    /// Returns `false` if another mutation is already in flight for
    /// `record_key`, in which case `mutation_id` is queued in FIFO order.
    pub fn try_acquire(&mut self, record_key: K, mutation_id: MutationId) -> bool {
        if let std::collections::hash_map::Entry::Vacant(slot) =
            self.in_flight.entry(record_key.clone())
        {
            slot.insert(mutation_id);
            true
        } else {
            let queue = self.queued.entry(record_key).or_default();
            if !queue.contains(&mutation_id) {
                queue.push_back(mutation_id);
            }
            false
        }
    }

    /// Marks `mutation_id` as settled for `record_key` and promotes the next
    /// queued mutation (if any) to in-flight, returning its [`MutationId`].
    pub fn settle(&mut self, record_key: &K, mutation_id: MutationId) -> Option<MutationId> {
        if self.in_flight.get(record_key) != Some(&mutation_id) {
            return None;
        }
        self.in_flight.remove(record_key);
        let next = self
            .queued
            .get_mut(record_key)
            .and_then(VecDeque::pop_front);
        if self.queued.get(record_key).is_some_and(VecDeque::is_empty) {
            self.queued.remove(record_key);
        }
        if let Some(next_id) = next {
            self.in_flight.insert(record_key.clone(), next_id);
        }
        next
    }

    /// Removes a mutation from the waiting queue if it has not yet been
    /// promoted to in-flight.
    pub fn remove_queued(&mut self, record_key: &K, mutation_id: MutationId) -> bool {
        let Some(queue) = self.queued.get_mut(record_key) else {
            return false;
        };
        let Some(pos) = queue.iter().position(|id| *id == mutation_id) else {
            return false;
        };
        queue.remove(pos);
        if queue.is_empty() {
            self.queued.remove(record_key);
        }
        true
    }

    /// The currently in-flight mutation for `record_key`, if any.
    #[must_use]
    pub fn in_flight_for(&self, record_key: &K) -> Option<MutationId> {
        self.in_flight.get(record_key).copied()
    }

    /// Whether `record_key` currently has an in-flight mutation.
    #[must_use]
    pub fn is_in_flight(&self, record_key: &K) -> bool {
        self.in_flight.contains_key(record_key)
    }

    /// Number of queued (waiting) mutations for `record_key`.
    #[must_use]
    pub fn queued_len(&self, record_key: &K) -> usize {
        self.queued.get(record_key).map_or(0, VecDeque::len)
    }

    /// Total number of currently in-flight mutations across all records.
    #[must_use]
    pub fn total_in_flight(&self) -> usize {
        self.in_flight.len()
    }
}

impl<K: Eq + Hash + Clone> Default for PerRecordFifo<K> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_same_record_while_allowing_distinct_records_concurrently() {
        let mut fifo = PerRecordFifo::<u64>::new();
        let m1 = MutationId::from_raw(1);
        let m2 = MutationId::from_raw(2);
        let m3 = MutationId::from_raw(3);
        let other = MutationId::from_raw(4);

        assert!(fifo.try_acquire(10, m1));
        assert!(!fifo.try_acquire(10, m2));
        assert!(!fifo.try_acquire(10, m3));
        // Distinct record acquires immediately.
        assert!(fifo.try_acquire(20, other));
        assert_eq!(fifo.total_in_flight(), 2);
        assert_eq!(fifo.queued_len(&10), 2);

        // Settling m1 promotes m2 strictly in FIFO order.
        assert_eq!(fifo.settle(&10, m1), Some(m2));
        assert_eq!(fifo.in_flight_for(&10), Some(m2));
        assert_eq!(fifo.settle(&10, m2), Some(m3));
        assert_eq!(fifo.settle(&10, m3), None);
        assert!(!fifo.is_in_flight(&10));
    }
}
