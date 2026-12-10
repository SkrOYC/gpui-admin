//! Coalescing half-open interval set over `usize` row indices.
//!
//! Used by [`crate::replica::entry::QueryEntry`] to track loaded and in-flight
//! row ranges and compute minimal missing fetch slices without duplicating
//! overlapping in-flight demands.

use std::ops::Range;

/// Sorted, disjoint, non-adjacent set of half-open `Range<usize>` intervals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RangeSet {
    intervals: Vec<Range<usize>>,
}

impl RangeSet {
    /// Creates an empty range set.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            intervals: Vec::new(),
        }
    }

    /// Inserts `range`, merging any overlapping or adjacent intervals.
    ///
    /// Empty ranges (`range.start >= range.end`) are ignored.
    pub fn insert(&mut self, range: Range<usize>) {
        if range.start >= range.end {
            return;
        }
        let mut start = range.start;
        let mut end = range.end;

        // First interval whose end >= start (adjacent or overlapping).
        let first = self
            .intervals
            .partition_point(|existing| existing.end < start);
        let mut last = first;
        while last < self.intervals.len() && self.intervals[last].start <= end {
            start = start.min(self.intervals[last].start);
            end = end.max(self.intervals[last].end);
            last += 1;
        }
        self.intervals
            .splice(first..last, std::iter::once(start..end));
    }

    /// Removes `range` from the set, splitting any interval that strictly
    /// contains it.
    ///
    /// Empty ranges (`range.start >= range.end`) are ignored.
    pub fn remove(&mut self, range: Range<usize>) {
        if range.start >= range.end {
            return;
        }
        let first = self
            .intervals
            .partition_point(|existing| existing.end <= range.start);
        if first == self.intervals.len() {
            return;
        }
        let mut last = first;
        let mut replacement = Vec::new();
        while last < self.intervals.len() && self.intervals[last].start < range.end {
            let existing = &self.intervals[last];
            if existing.start < range.start {
                replacement.push(existing.start..range.start);
            }
            if existing.end > range.end {
                replacement.push(range.end..existing.end);
            }
            last += 1;
        }
        if last > first {
            self.intervals.splice(first..last, replacement);
        }
    }

    /// Whether `index` is contained in any interval of this set.
    #[must_use]
    pub fn contains(&self, index: usize) -> bool {
        let pos = self.intervals.partition_point(|r| r.end <= index);
        self.intervals
            .get(pos)
            .is_some_and(|r| r.start <= index && index < r.end)
    }

    /// Whether every index in `range` is contained in this set.
    ///
    /// Empty ranges are vacuously contained.
    #[must_use]
    pub fn contains_range(&self, range: Range<usize>) -> bool {
        if range.start >= range.end {
            return true;
        }
        let pos = self.intervals.partition_point(|r| r.end <= range.start);
        self.intervals
            .get(pos)
            .is_some_and(|r| r.start <= range.start && range.end <= r.end)
    }

    /// Returns the maximal disjoint sub-ranges of `demanded` that are NOT
    /// covered by this set.
    #[must_use]
    pub fn difference(&self, demanded: Range<usize>) -> Vec<Range<usize>> {
        if demanded.start >= demanded.end {
            return Vec::new();
        }
        let mut missing = Vec::new();
        let mut cursor = demanded.start;
        let start_idx = self.intervals.partition_point(|r| r.end <= cursor);
        for interval in &self.intervals[start_idx..] {
            if interval.start >= demanded.end {
                break;
            }
            if interval.start > cursor {
                missing.push(cursor..interval.start.min(demanded.end));
            }
            cursor = cursor.max(interval.end);
            if cursor >= demanded.end {
                break;
            }
        }
        if cursor < demanded.end {
            missing.push(cursor..demanded.end);
        }
        missing
    }

    /// Returns the union of `self` and `other`.
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        let mut out = self.clone();
        for range in &other.intervals {
            out.insert(range.clone());
        }
        out
    }

    /// Removes all intervals from this set.
    pub fn clear(&mut self) {
        self.intervals.clear();
    }

    /// Whether the set contains no indices.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.intervals.is_empty()
    }

    /// Total number of indices covered across all intervals.
    #[must_use]
    pub fn len(&self) -> usize {
        self.intervals
            .iter()
            .fold(0usize, |acc, r| acc.saturating_add(r.end - r.start))
    }

    /// Number of disjoint coalesced intervals stored.
    #[must_use]
    pub fn interval_count(&self) -> usize {
        self.intervals.len()
    }

    /// Iterates over the disjoint coalesced intervals in ascending order.
    pub fn iter(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        self.intervals.iter().cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_adjacent_and_overlapping_ranges() {
        let mut set = RangeSet::new();
        set.insert(10..20);
        set.insert(0..10);
        set.insert(25..30);
        set.insert(18..26);
        assert_eq!(set.interval_count(), 1);
        assert_eq!(set.iter().collect::<Vec<_>>(), vec![0..30]);
        assert_eq!(set.len(), 30);
        assert!(set.contains(0));
        assert!(set.contains(29));
        assert!(!set.contains(30));
        assert!(set.contains_range(5..25));
        assert!(!set.contains_range(5..31));
    }

    #[test]
    fn difference_computes_exact_missing_gaps() {
        let mut set = RangeSet::new();
        set.insert(10..20);
        set.insert(30..40);

        assert_eq!(set.difference(0..50), vec![0..10, 20..30, 40..50]);
        assert_eq!(set.difference(12..18), Vec::<Range<usize>>::new());
        assert_eq!(set.difference(15..35), vec![20..30]);
        assert_eq!(set.difference(5..5), Vec::<Range<usize>>::new());
    }

    #[test]
    fn remove_splits_and_trims_intervals() {
        let mut set = RangeSet::new();
        set.insert(0..100);
        set.remove(20..40);
        assert_eq!(set.iter().collect::<Vec<_>>(), vec![0..20, 40..100]);

        set.remove(0..10);
        set.remove(90..120);
        assert_eq!(set.iter().collect::<Vec<_>>(), vec![10..20, 40..90]);
        assert_eq!(set.len(), 60);
    }

    #[test]
    fn union_combines_loaded_and_in_flight() {
        let mut loaded = RangeSet::new();
        loaded.insert(0..50);
        let mut in_flight = RangeSet::new();
        in_flight.insert(50..100);
        in_flight.insert(200..250);

        let covered = loaded.union(&in_flight);
        assert_eq!(covered.difference(0..300), vec![100..200, 250..300]);
    }
}
