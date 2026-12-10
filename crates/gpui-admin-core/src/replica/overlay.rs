//! Read-time overlay layer and provisional band for pending/failed creates
//! (ADR-005, CAP-019, CAP-021).
//!
//! Pending updates and deletes are stacked per-record so subtraction-only
//! rollback always restores either the next remaining pending overlay or
//! pure canonical server truth. Pending and failed creates live in a
//! [`ProvisionalBand`] with client-evaluated simple-predicate membership;
//! server ordering is never faked.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::mutation::MutationId;
use crate::provider::{FilterClause, FilterOp, FilterValue, Resource};
use crate::replica::entry::QueryKey;

/// Client-local identifier for a pending or failed create in a
/// [`ProvisionalBand`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProvisionalId(u64);

impl ProvisionalId {
    /// Raw monotonic sequence number.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// Lifecycle state of an entry in the [`ProvisionalBand`].
pub enum ProvisionalStatus<R: Resource> {
    /// Staged in the undo window; not yet dispatched to the provider.
    Staged,
    /// Dispatched to the provider; awaiting settlement.
    InFlight,
    /// Rejected or failed on dispatch; stays in the band in error state with
    /// preserved payload so the operator can retry or discard.
    Failed {
        /// Normalized failure summary.
        error: String,
        /// Per-field validation errors, when the rejection was validation.
        field_errors: Vec<(R::Field, String)>,
    },
}

impl<R: Resource> Clone for ProvisionalStatus<R> {
    fn clone(&self) -> Self {
        match self {
            Self::Staged => Self::Staged,
            Self::InFlight => Self::InFlight,
            Self::Failed {
                error,
                field_errors,
            } => Self::Failed {
                error: error.clone(),
                field_errors: field_errors.clone(),
            },
        }
    }
}

impl<R: Resource> PartialEq for ProvisionalStatus<R> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Staged, Self::Staged) | (Self::InFlight, Self::InFlight) => true,
            (
                Self::Failed {
                    error: e1,
                    field_errors: f1,
                },
                Self::Failed {
                    error: e2,
                    field_errors: f2,
                },
            ) => e1 == e2 && f1 == f2,
            _ => false,
        }
    }
}

impl<R: Resource> Eq for ProvisionalStatus<R> {}

impl<R: Resource> fmt::Debug for ProvisionalStatus<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Staged => f.write_str("Staged"),
            Self::InFlight => f.write_str("InFlight"),
            Self::Failed {
                error,
                field_errors,
            } => f
                .debug_struct("Failed")
                .field("error", error)
                .field("field_errors", field_errors)
                .finish(),
        }
    }
}

/// One pending or failed create held in the [`ProvisionalBand`].
pub struct ProvisionalCreate<R: Resource> {
    provisional_id: ProvisionalId,
    mutation_id: MutationId,
    payload: R::CreatePayload,
    preview_fields: Vec<(R::Field, FilterValue)>,
    status: ProvisionalStatus<R>,
}

impl<R: Resource> ProvisionalCreate<R> {
    /// Client-local provisional identifier.
    #[must_use]
    pub const fn provisional_id(&self) -> ProvisionalId {
        self.provisional_id
    }

    /// Associated mutation lifecycle identifier.
    #[must_use]
    pub const fn mutation_id(&self) -> MutationId {
        self.mutation_id
    }

    /// Preserved create payload for dispatch or explicit retry.
    #[must_use]
    pub fn payload(&self) -> &R::CreatePayload {
        &self.payload
    }

    /// Typed preview field values used for client-evaluated simple-predicate
    /// membership checks.
    #[must_use]
    pub fn preview_fields(&self) -> &[(R::Field, FilterValue)] {
        &self.preview_fields
    }

    /// Reads the preview value for `field`, if supplied.
    #[must_use]
    pub fn field_value(&self, field: R::Field) -> Option<&FilterValue> {
        self.preview_fields
            .iter()
            .find(|(f, _)| *f == field)
            .map(|(_, v)| v)
    }

    /// Current provisional lifecycle status.
    #[must_use]
    pub fn status(&self) -> &ProvisionalStatus<R> {
        &self.status
    }

    /// Whether this provisional create is in an error state awaiting retry or discard.
    #[must_use]
    pub fn is_failed(&self) -> bool {
        matches!(self.status, ProvisionalStatus::Failed { .. })
    }

    /// Whether this provisional create matches `key`'s simple typed filters
    /// (and optional search term) via client-side evaluation.
    ///
    /// Ordering is never faked; matching entries appear in the provisional band
    /// in insertion order.
    #[must_use]
    pub fn matches_query(&self, key: &QueryKey<R>) -> bool {
        for clause in key.filters() {
            let actual = self.field_value(clause.field).unwrap_or(&FilterValue::Null);
            if !eval_simple_predicate(actual, clause) {
                return false;
            }
        }
        if let Some(term) = key.search() {
            let needle = term.to_lowercase();
            let matched = self.preview_fields.iter().any(|(_, val)| {
                matches!(val, FilterValue::Text(text) if text.to_lowercase().contains(&needle))
            });
            if !matched {
                return false;
            }
        }
        true
    }
}

impl<R: Resource> fmt::Debug for ProvisionalCreate<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProvisionalCreate")
            .field("provisional_id", &self.provisional_id)
            .field("mutation_id", &self.mutation_id)
            .field("status", &self.status)
            .field("preview_fields", &self.preview_fields)
            .finish_non_exhaustive()
    }
}

/// Provisional band holding pending and failed creates for a [`Resource`]
/// (ADR-005, CAP-019).
pub struct ProvisionalBand<R: Resource> {
    next_id: u64,
    entries: Vec<ProvisionalCreate<R>>,
}

impl<R: Resource> ProvisionalBand<R> {
    /// Creates an empty provisional band.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next_id: 1,
            entries: Vec::new(),
        }
    }

    /// Inserts a newly staged create into the provisional band.
    pub fn insert(
        &mut self,
        mutation_id: MutationId,
        payload: R::CreatePayload,
        preview_fields: Vec<(R::Field, FilterValue)>,
    ) -> ProvisionalId {
        let provisional_id = ProvisionalId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        self.entries.push(ProvisionalCreate {
            provisional_id,
            mutation_id,
            payload,
            preview_fields,
            status: ProvisionalStatus::Staged,
        });
        provisional_id
    }

    /// Looks up a provisional create by [`ProvisionalId`].
    #[must_use]
    pub fn get(&self, id: ProvisionalId) -> Option<&ProvisionalCreate<R>> {
        self.entries.iter().find(|e| e.provisional_id == id)
    }

    /// Looks up a provisional create by [`MutationId`].
    #[must_use]
    pub fn by_mutation(&self, mutation_id: MutationId) -> Option<&ProvisionalCreate<R>> {
        self.entries.iter().find(|e| e.mutation_id == mutation_id)
    }

    /// Transitions a provisional create to [`ProvisionalStatus::InFlight`].
    pub fn mark_in_flight(&mut self, id: ProvisionalId) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.provisional_id == id) {
            entry.status = ProvisionalStatus::InFlight;
            true
        } else {
            false
        }
    }

    /// Transitions a provisional create to [`ProvisionalStatus::Failed`],
    /// preserving its payload for explicit retry or discard.
    pub fn mark_failed(
        &mut self,
        id: ProvisionalId,
        error: impl Into<String>,
        field_errors: Vec<(R::Field, String)>,
    ) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.provisional_id == id) {
            entry.status = ProvisionalStatus::Failed {
                error: error.into(),
                field_errors,
            };
            true
        } else {
            false
        }
    }

    /// Re-stages a failed provisional create with a new [`MutationId`] for retry.
    pub fn restage_for_retry(&mut self, id: ProvisionalId, new_mutation_id: MutationId) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.provisional_id == id)
            && matches!(entry.status, ProvisionalStatus::Failed { .. })
        {
            entry.mutation_id = new_mutation_id;
            entry.status = ProvisionalStatus::Staged;
            return true;
        }
        false
    }

    /// Removes and returns a provisional create (on confirm, revoke, or discard).
    pub fn remove(&mut self, id: ProvisionalId) -> Option<ProvisionalCreate<R>> {
        self.entries
            .iter()
            .position(|e| e.provisional_id == id)
            .map(|pos| self.entries.remove(pos))
    }

    /// All provisional creates in insertion order.
    #[must_use]
    pub fn entries(&self) -> &[ProvisionalCreate<R>] {
        &self.entries
    }

    /// Provisional creates whose preview fields match `key`'s simple typed
    /// predicates, in insertion order.
    #[must_use]
    pub fn matching_entries(&self, key: &QueryKey<R>) -> Vec<&ProvisionalCreate<R>> {
        self.entries
            .iter()
            .filter(|entry| entry.matches_query(key))
            .collect()
    }

    /// Number of provisional creates currently in the band.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the provisional band is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<R: Resource> Default for ProvisionalBand<R> {
    fn default() -> Self {
        Self::new()
    }
}

impl<R: Resource> fmt::Debug for ProvisionalBand<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProvisionalBand")
            .field("resource", &R::KEY)
            .field("len", &self.entries.len())
            .finish_non_exhaustive()
    }
}

/// Kind of per-record read-time overlay stacked for a mutation.
pub enum OverlayEffect<R: Resource> {
    /// Optimistic updated record snapshot.
    Update(Arc<R::Record>),
    /// Optimistic deletion (hides the record on read).
    Delete,
}

impl<R: Resource> Clone for OverlayEffect<R> {
    fn clone(&self) -> Self {
        match self {
            Self::Update(rec) => Self::Update(Arc::clone(rec)),
            Self::Delete => Self::Delete,
        }
    }
}

impl<R: Resource> fmt::Debug for OverlayEffect<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Update(_) => f.debug_tuple("Update").field(&R::KEY).finish(),
            Self::Delete => f.write_str("Delete"),
        }
    }
}

/// Per-record stack of pending optimistic overlays, supporting subtraction-only
/// removal of any individual mutation while preserving earlier or later pending
/// overlays on the same record.
pub struct OverlayStack<R: Resource> {
    per_record: HashMap<R::Id, Vec<(MutationId, OverlayEffect<R>)>>,
}

impl<R: Resource> OverlayStack<R> {
    /// Creates an empty overlay stack.
    #[must_use]
    pub fn new() -> Self {
        Self {
            per_record: HashMap::new(),
        }
    }

    /// Pushes an overlay effect for `(id, mutation_id)` onto the top of `id`'s stack.
    pub fn push(&mut self, id: R::Id, mutation_id: MutationId, effect: OverlayEffect<R>) {
        self.per_record
            .entry(id)
            .or_default()
            .push((mutation_id, effect));
    }

    /// Removes `mutation_id`'s overlay from `id`'s stack (subtraction-only) and
    /// returns the new top-of-stack overlay, if any remains.
    pub fn remove(&mut self, id: &R::Id, mutation_id: MutationId) -> Option<OverlayEffect<R>> {
        let stack = self.per_record.get_mut(id)?;
        if let Some(pos) = stack.iter().position(|(mid, _)| *mid == mutation_id) {
            stack.remove(pos);
        }
        let top = stack.last().map(|(_, eff)| eff.clone());
        if stack.is_empty() {
            self.per_record.remove(id);
        }
        top
    }

    /// Active (topmost) overlay for `id`, if any.
    #[must_use]
    pub fn active(&self, id: &R::Id) -> Option<&OverlayEffect<R>> {
        self.per_record
            .get(id)
            .and_then(|stack| stack.last())
            .map(|(_, eff)| eff)
    }

    /// Number of stacked overlays for `id`.
    #[must_use]
    pub fn depth(&self, id: &R::Id) -> usize {
        self.per_record.get(id).map_or(0, Vec::len)
    }

    /// Whether no overlays are currently stacked for any record.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.per_record.is_empty()
    }
}

impl<R: Resource> Default for OverlayStack<R> {
    fn default() -> Self {
        Self::new()
    }
}

impl<R: Resource> fmt::Debug for OverlayStack<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OverlayStack")
            .field("resource", &R::KEY)
            .field("record_count", &self.per_record.len())
            .finish()
    }
}

fn eval_simple_predicate<R: Resource>(actual: &FilterValue, clause: &FilterClause<R>) -> bool {
    let ord = || compare_non_null(actual, &clause.value);
    match clause.op {
        FilterOp::Eq => ord() == Some(Ordering::Equal),
        FilterOp::Neq => ord().is_some_and(Ordering::is_ne),
        FilterOp::Gt => ord() == Some(Ordering::Greater),
        FilterOp::Gte => matches!(ord(), Some(Ordering::Greater | Ordering::Equal)),
        FilterOp::Lt => ord() == Some(Ordering::Less),
        FilterOp::Lte => matches!(ord(), Some(Ordering::Less | Ordering::Equal)),
        FilterOp::IsNull => *actual == FilterValue::Null,
        FilterOp::IsNotNull => *actual != FilterValue::Null,
        FilterOp::In => match &clause.value {
            FilterValue::List(values) => values
                .iter()
                .any(|v| compare_non_null(actual, v) == Some(Ordering::Equal)),
            _ => false,
        },
        FilterOp::Contains => match (actual, &clause.value) {
            (FilterValue::Text(text), FilterValue::Text(part)) => text.contains(part.as_str()),
            _ => false,
        },
    }
}

fn compare_non_null(a: &FilterValue, b: &FilterValue) -> Option<Ordering> {
    use FilterValue as V;
    if matches!(a, V::Null) || matches!(b, V::Null) {
        return None;
    }
    match (a, b) {
        (V::Bool(x), V::Bool(y)) => x.partial_cmp(y),
        (V::I32(x), V::I32(y)) => x.partial_cmp(y),
        (V::I64(x), V::I64(y)) => x.partial_cmp(y),
        (V::I32(x), V::I64(y)) => i64::from(*x).partial_cmp(y),
        (V::I64(x), V::I32(y)) => x.partial_cmp(&i64::from(*y)),
        (V::F64(x), V::F64(y)) => x.partial_cmp(y),
        (V::Decimal(x), V::Decimal(y)) => x.partial_cmp(y),
        (V::Text(x), V::Text(y)) => x.partial_cmp(y),
        (V::Date(x), V::Date(y)) => x.partial_cmp(y),
        (V::Time(x), V::Time(y)) => x.partial_cmp(y),
        (V::TimestampNaive(x), V::TimestampNaive(y)) => x.partial_cmp(y),
        (V::TimestampAware(x), V::TimestampAware(y)) => x.partial_cmp(y),
        (V::Uuid(x), V::Uuid(y)) => x.partial_cmp(y),
        _ => None,
    }
}
