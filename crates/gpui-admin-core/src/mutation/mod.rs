//! Mutation Coordinator (R3): staged optimistic overlays, undo windows with
//! zero-dispatch revocation, per-record FIFO dispatch, provisional band for
//! pending/failed creates, and confirm/rollback settlement routing
//! (ADR-005, ADR-009, GA-D003).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use crate::provider::{DataProvider, FilterValue, MutationError, Resource, UpdatePatch};
use crate::replica::Replica;
use crate::replica::overlay::{OverlayEffect, OverlayStack, ProvisionalCreate, ProvisionalId};

pub mod fifo;
pub mod settle;

pub use fifo::PerRecordFifo;
pub use settle::{
    FeedbackEvent, FullSettlement, MutationKind, route_confirmed_update_invalidation,
};

/// Default undo window duration when not overridden per Resource.
pub const DEFAULT_UNDO_WINDOW: Duration = Duration::from_secs(5);

/// Stable identifier for one staged mutation in a [`MutationCoordinator`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MutationId(u64);

impl MutationId {
    /// Raw monotonic sequence number.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }

    /// Constructs a [`MutationId`] from a raw sequence number (for tests).
    #[cfg(test)]
    #[must_use]
    pub(crate) const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

/// Lifecycle state of a mutation (ADR-005).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MutationState {
    /// Overlay is staged on the replica; undo window is running and nothing has
    /// been dispatched to the provider.
    Staged,
    /// Undo window elapsed; mutation is dispatched to the provider.
    InFlight,
    /// Provider confirmed; canonical truth installed and overlay graduated.
    Confirmed,
    /// Provider rejected or failed; overlay rolled back by subtraction.
    RolledBack,
    /// Operator revoked during the undo window; overlay removed and never dispatched.
    Revoked,
}

/// Outcome of dispatching a due update mutation to a [`DataProvider`].
pub enum Settlement<R: Resource> {
    /// Provider confirmed the mutation; canonical truth installed into replica.
    Confirmed(Arc<R::Record>),
    /// Backend validation failed; overlay rolled back and errors routed to fields.
    FieldValidation {
        /// Typed per-field validation errors from the backend.
        errors: Vec<(R::Field, String)>,
        /// Preserved sparse patch for in-place retry/correction.
        patch: UpdatePatch<R>,
        /// Baseline record at the time of save.
        previous: R::Record,
    },
    /// Other rejection or transport failure; overlay rolled back, input preserved.
    Failed {
        /// Provider error taxonomy value.
        error: MutationError<R>,
        /// Preserved sparse patch for retry or discard.
        patch: UpdatePatch<R>,
        /// Baseline record at the time of save.
        previous: R::Record,
    },
}

impl<R: Resource> fmt::Debug for Settlement<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Confirmed(_) => f.debug_tuple("Confirmed").field(&R::KEY).finish(),
            Self::FieldValidation { errors, patch, .. } => f
                .debug_struct("FieldValidation")
                .field("errors", errors)
                .field("patch", patch)
                .finish_non_exhaustive(),
            Self::Failed { error, patch, .. } => f
                .debug_struct("Failed")
                .field("error", error)
                .field("patch", patch)
                .finish_non_exhaustive(),
        }
    }
}

/// Envelope describing a due update ready to send to a [`DataProvider`].
pub struct DispatchedUpdate<R: Resource> {
    /// Mutation lifecycle identifier.
    pub mutation_id: MutationId,
    /// Target record identity.
    pub id: R::Id,
    /// Sparse patch of dirty fields.
    pub patch: UpdatePatch<R>,
    /// Baseline record at save time.
    pub previous: R::Record,
}

impl<R: Resource> fmt::Debug for DispatchedUpdate<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DispatchedUpdate")
            .field("mutation_id", &self.mutation_id)
            .field("id", &self.id)
            .field("patch", &self.patch)
            .finish_non_exhaustive()
    }
}

/// Envelope describing a due delete ready to send to a [`DataProvider`].
pub struct DispatchedDelete<R: Resource> {
    /// Mutation lifecycle identifier.
    pub mutation_id: MutationId,
    /// Target record identity.
    pub id: R::Id,
    /// Baseline record at delete time.
    pub previous: R::Record,
}

impl<R: Resource> fmt::Debug for DispatchedDelete<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DispatchedDelete")
            .field("mutation_id", &self.mutation_id)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

struct PendingUpdate<R: Resource> {
    id: R::Id,
    patch: UpdatePatch<R>,
    previous: R::Record,
    due_at: Duration,
}

struct PendingDelete<R: Resource> {
    id: R::Id,
    previous: R::Record,
    due_at: Duration,
}

struct PendingCreate {
    provisional_id: ProvisionalId,
    due_at: Duration,
}

enum StagedOp<R: Resource> {
    Update(PendingUpdate<R>),
    Delete(PendingDelete<R>),
    Create(PendingCreate),
}

impl<R: Resource> StagedOp<R> {
    const fn due_at(&self) -> Duration {
        match self {
            Self::Update(u) => u.due_at,
            Self::Delete(d) => d.due_at,
            Self::Create(c) => c.due_at,
        }
    }

    const fn kind(&self) -> MutationKind {
        match self {
            Self::Update(_) => MutationKind::Update,
            Self::Delete(_) => MutationKind::Delete,
            Self::Create(_) => MutationKind::Create,
        }
    }

    fn record_id(&self) -> Option<&R::Id> {
        match self {
            Self::Update(u) => Some(&u.id),
            Self::Delete(d) => Some(&d.id),
            Self::Create(_) => None,
        }
    }
}

enum InFlightOp<R: Resource> {
    Update {
        id: R::Id,
        patch: UpdatePatch<R>,
        previous: R::Record,
    },
    Delete {
        id: R::Id,
        previous: R::Record,
    },
    Create {
        provisional_id: ProvisionalId,
    },
}

/// Mutation Coordinator for a single [`Resource`] (ADR-005, GA-D003).
///
/// Manages:
/// - Three-state overlay lifecycle (`Staged` → `InFlight` → `Confirmed` /
///   `RolledBack` / `Revoked`).
/// - Deterministic logical clock (`now` + [`Self::advance`]) driving undo
///   windows.
/// - Per-record FIFO dispatch via [`PerRecordFifo`]: at most one mutation per
///   record is in flight at any time.
/// - Stacked per-record overlays via [`OverlayStack`] so subtraction-only
///   rollback never requires a compensating write.
/// - Provisional band lifecycle for pending/failed creates with retry/discard.
/// - Typed [`FeedbackEvent`] emission for form/shell settlement routing.
pub struct MutationCoordinator<R: Resource> {
    undo_window: Duration,
    now: Duration,
    next_id: u64,
    states: BTreeMap<MutationId, MutationState>,
    staged: BTreeMap<MutationId, StagedOp<R>>,
    in_flight: BTreeMap<MutationId, InFlightOp<R>>,
    fifo: PerRecordFifo<R::Id>,
    overlays: OverlayStack<R>,
    feedback: Vec<FeedbackEvent<R>>,
}

impl<R: Resource> MutationCoordinator<R> {
    /// Creates a coordinator with the given `undo_window` duration.
    #[must_use]
    pub fn new(undo_window: Duration) -> Self {
        Self {
            undo_window,
            now: Duration::ZERO,
            next_id: 1,
            states: BTreeMap::new(),
            staged: BTreeMap::new(),
            in_flight: BTreeMap::new(),
            fifo: PerRecordFifo::new(),
            overlays: OverlayStack::new(),
            feedback: Vec::new(),
        }
    }

    fn alloc_id(&mut self) -> MutationId {
        let id = MutationId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// The configured undo window duration.
    #[must_use]
    pub const fn undo_window(&self) -> Duration {
        self.undo_window
    }

    /// Current logical clock position.
    #[must_use]
    pub const fn now(&self) -> Duration {
        self.now
    }

    /// Advances the logical clock by `delta`.
    pub fn advance(&mut self, delta: Duration) {
        self.now = self.now.saturating_add(delta);
    }

    /// Current lifecycle state of `mutation_id`, if known.
    #[must_use]
    pub fn state(&self, mutation_id: MutationId) -> Option<MutationState> {
        self.states.get(&mutation_id).copied()
    }

    /// Whether `mutation_id` is still staged and its undo window has elapsed.
    #[must_use]
    pub fn is_due(&self, mutation_id: MutationId) -> bool {
        self.staged
            .get(&mutation_id)
            .is_some_and(|pending| self.now >= pending.due_at())
    }

    /// Number of staged mutations currently waiting in their undo window (or
    /// waiting in the per-record FIFO queue for an earlier mutation to settle).
    #[must_use]
    pub fn staged_count(&self) -> usize {
        self.staged.len()
    }

    /// Number of mutations currently in flight across all records and creates.
    #[must_use]
    pub fn in_flight_count(&self) -> usize {
        self.in_flight.len()
    }

    /// Read-only access to the per-record FIFO dispatcher state.
    #[must_use]
    pub fn fifo(&self) -> &PerRecordFifo<R::Id> {
        &self.fifo
    }

    /// Drains all emitted settlement and revocation [`FeedbackEvent`]s.
    pub fn take_feedback(&mut self) -> Vec<FeedbackEvent<R>> {
        std::mem::take(&mut self.feedback)
    }

    /// Stages an optimistic update: immediately installs `optimistic` as an
    /// overlay on `replica` (visible within one frame, NFC-03) and starts the
    /// undo window without dispatching to any provider.
    pub fn stage_update(
        &mut self,
        replica: &mut Replica<R>,
        id: R::Id,
        patch: UpdatePatch<R>,
        previous: R::Record,
        optimistic: R::Record,
    ) -> MutationId {
        let mutation_id = self.alloc_id();
        let arc = replica.stage_overlay(id.clone(), optimistic);
        self.overlays
            .push(id.clone(), mutation_id, OverlayEffect::Update(arc));

        self.states.insert(mutation_id, MutationState::Staged);
        self.staged.insert(
            mutation_id,
            StagedOp::Update(PendingUpdate {
                id,
                patch,
                previous,
                due_at: self.now.saturating_add(self.undo_window),
            }),
        );
        mutation_id
    }

    /// Stages an optimistic delete (confirmation-gated before calling this
    /// method, CAP-024): immediately hides `id` on read via a delete overlay
    /// without mutating canonical server truth, and starts the undo window.
    pub fn stage_delete(
        &mut self,
        replica: &mut Replica<R>,
        id: R::Id,
        previous: R::Record,
    ) -> MutationId {
        let mutation_id = self.alloc_id();
        replica.stage_delete_overlay(id.clone());
        self.overlays
            .push(id.clone(), mutation_id, OverlayEffect::Delete);

        self.states.insert(mutation_id, MutationState::Staged);
        self.staged.insert(
            mutation_id,
            StagedOp::Delete(PendingDelete {
                id,
                previous,
                due_at: self.now.saturating_add(self.undo_window),
            }),
        );
        mutation_id
    }

    /// Stages a pending create into `replica`'s provisional band (CAP-019)
    /// without faking a server-ordered row position, and starts the undo window.
    pub fn stage_create(
        &mut self,
        replica: &mut Replica<R>,
        payload: R::CreatePayload,
        preview_fields: Vec<(R::Field, FilterValue)>,
    ) -> (MutationId, ProvisionalId) {
        let mutation_id = self.alloc_id();
        let provisional_id =
            replica
                .provisional_band_mut()
                .insert(mutation_id, payload, preview_fields);
        replica.notify_all_entries();

        self.states.insert(mutation_id, MutationState::Staged);
        self.staged.insert(
            mutation_id,
            StagedOp::Create(PendingCreate {
                provisional_id,
                due_at: self.now.saturating_add(self.undo_window),
            }),
        );
        (mutation_id, provisional_id)
    }

    /// Re-stages a failed provisional create for explicit retry (CAP-021),
    /// minting a new [`MutationId`] and undo window using its preserved payload.
    pub fn retry_create(
        &mut self,
        replica: &mut Replica<R>,
        provisional_id: ProvisionalId,
    ) -> Option<MutationId> {
        let mutation_id = self.alloc_id();
        if !replica
            .provisional_band_mut()
            .restage_for_retry(provisional_id, mutation_id)
        {
            return None;
        }
        replica.notify_all_entries();
        self.states.insert(mutation_id, MutationState::Staged);
        self.staged.insert(
            mutation_id,
            StagedOp::Create(PendingCreate {
                provisional_id,
                due_at: self.now.saturating_add(self.undo_window),
            }),
        );
        Some(mutation_id)
    }

    /// Discards a failed (or staged) provisional create, removing it from the
    /// provisional band without dispatching anything.
    pub fn discard_create(
        &mut self,
        replica: &mut Replica<R>,
        provisional_id: ProvisionalId,
    ) -> Option<ProvisionalCreate<R>> {
        let removed = replica.provisional_band_mut().remove(provisional_id)?;
        let mid = removed.mutation_id();
        if self.staged.remove(&mid).is_some() {
            self.states.insert(mid, MutationState::Revoked);
        }
        replica.notify_all_entries();
        Some(removed)
    }

    /// Revokes a staged mutation during its undo window (or while still queued
    /// behind an earlier in-flight mutation on the same record).
    ///
    /// Removes the staged overlay from `replica` by subtraction (restoring the
    /// next remaining overlay or canonical server truth) and ensures the
    /// mutation is never dispatched. Returns `true` if the mutation was staged
    /// and revoked, or `false` if it was already in flight, settled, revoked,
    /// or unknown.
    pub fn revoke(&mut self, replica: &mut Replica<R>, mutation_id: MutationId) -> bool {
        let Some(pending) = self.staged.remove(&mutation_id) else {
            return false;
        };
        let kind = pending.kind();
        self.states.insert(mutation_id, MutationState::Revoked);

        match pending {
            StagedOp::Update(u) => {
                self.fifo.remove_queued(&u.id, mutation_id);
                let top = self.overlays.remove(&u.id, mutation_id);
                replica.sync_overlay_effect(&u.id, top);
                self.feedback.push(FeedbackEvent::Revoked {
                    mutation_id,
                    kind,
                    id: Some(u.id),
                    provisional_id: None,
                });
            }
            StagedOp::Delete(d) => {
                self.fifo.remove_queued(&d.id, mutation_id);
                let top = self.overlays.remove(&d.id, mutation_id);
                replica.sync_overlay_effect(&d.id, top);
                self.feedback.push(FeedbackEvent::Revoked {
                    mutation_id,
                    kind,
                    id: Some(d.id),
                    provisional_id: None,
                });
            }
            StagedOp::Create(c) => {
                replica.provisional_band_mut().remove(c.provisional_id);
                replica.notify_all_entries();
                self.feedback.push(FeedbackEvent::Revoked {
                    mutation_id,
                    kind,
                    id: None,
                    provisional_id: Some(c.provisional_id),
                });
            }
        }
        true
    }

    /// Transitions eligible due updates to `InFlight`, strictly respecting
    /// per-record FIFO (at most one mutation in flight per record).
    ///
    /// A second due update targeting a record that already has an in-flight
    /// mutation remains queued until the first settles via [`Self::settle_update`].
    pub fn begin_due_updates(&mut self) -> Vec<DispatchedUpdate<R>> {
        let candidates: Vec<MutationId> = self
            .staged
            .iter()
            .filter_map(|(mid, op)| {
                matches!(op, StagedOp::Update(u) if self.now >= u.due_at).then_some(*mid)
            })
            .collect();

        let mut ready = Vec::new();
        for mid in candidates {
            let Some(record_id) = self.staged.get(&mid).and_then(StagedOp::record_id).cloned()
            else {
                continue;
            };
            let acquired = self.fifo.in_flight_for(&record_id) == Some(mid)
                || self.fifo.try_acquire(record_id, mid);
            if !acquired {
                continue;
            }
            if let Some(StagedOp::Update(u)) = self.staged.remove(&mid) {
                self.states.insert(mid, MutationState::InFlight);
                let envelope = DispatchedUpdate {
                    mutation_id: mid,
                    id: u.id.clone(),
                    patch: u.patch.clone(),
                    previous: u.previous.clone(),
                };
                self.in_flight.insert(
                    mid,
                    InFlightOp::Update {
                        id: u.id,
                        patch: u.patch,
                        previous: u.previous,
                    },
                );
                ready.push(envelope);
            }
        }
        ready
    }

    /// Transitions eligible due deletes to `InFlight`, strictly respecting
    /// per-record FIFO.
    pub fn begin_due_deletes(&mut self) -> Vec<DispatchedDelete<R>> {
        let candidates: Vec<MutationId> = self
            .staged
            .iter()
            .filter_map(|(mid, op)| {
                matches!(op, StagedOp::Delete(d) if self.now >= d.due_at).then_some(*mid)
            })
            .collect();

        let mut ready = Vec::new();
        for mid in candidates {
            let Some(record_id) = self.staged.get(&mid).and_then(StagedOp::record_id).cloned()
            else {
                continue;
            };
            let acquired = self.fifo.in_flight_for(&record_id) == Some(mid)
                || self.fifo.try_acquire(record_id, mid);
            if !acquired {
                continue;
            }
            if let Some(StagedOp::Delete(d)) = self.staged.remove(&mid) {
                self.states.insert(mid, MutationState::InFlight);
                let envelope = DispatchedDelete {
                    mutation_id: mid,
                    id: d.id.clone(),
                    previous: d.previous.clone(),
                };
                self.in_flight.insert(
                    mid,
                    InFlightOp::Delete {
                        id: d.id,
                        previous: d.previous,
                    },
                );
                ready.push(envelope);
            }
        }
        ready
    }

    /// Transitions due staged creates to `InFlight` and marks their
    /// provisional-band entries `InFlight`.
    pub fn begin_due_creates(
        &mut self,
        replica: &mut Replica<R>,
    ) -> Vec<(MutationId, ProvisionalId)> {
        let candidates: Vec<MutationId> = self
            .staged
            .iter()
            .filter_map(|(mid, op)| {
                matches!(op, StagedOp::Create(c) if self.now >= c.due_at).then_some(*mid)
            })
            .collect();

        let mut ready = Vec::new();
        for mid in candidates {
            if let Some(StagedOp::Create(c)) = self.staged.remove(&mid) {
                self.states.insert(mid, MutationState::InFlight);
                replica
                    .provisional_band_mut()
                    .mark_in_flight(c.provisional_id);
                self.in_flight.insert(
                    mid,
                    InFlightOp::Create {
                        provisional_id: c.provisional_id,
                    },
                );
                ready.push((mid, c.provisional_id));
            }
        }
        if !ready.is_empty() {
            replica.notify_all_entries();
        }
        ready
    }

    /// Settles an in-flight update mutation:
    /// - Confirmed: installs canonical truth, subtracts this mutation's overlay,
    ///   routes field-aware invalidation, releases per-record FIFO slot.
    /// - FieldValidation / Failed: rolls back overlay strictly by subtraction,
    ///   preserves patch + previous, emits [`FeedbackEvent`], releases FIFO slot.
    pub fn settle_update(
        &mut self,
        replica: &mut Replica<R>,
        mutation_id: MutationId,
        result: Result<R::Record, MutationError<R>>,
    ) -> Option<Settlement<R>> {
        let Some(InFlightOp::Update {
            id,
            patch,
            previous,
        }) = self.in_flight.remove(&mutation_id)
        else {
            return None;
        };

        let remaining_overlay = self.overlays.remove(&id, mutation_id);
        let _promoted = self.fifo.settle(&id, mutation_id);

        match result {
            Ok(canonical) => {
                let dirty = patch.dirty();
                let arc = replica.store_mut().install_record(id.clone(), canonical);
                replica.sync_overlay_effect(&id, remaining_overlay);
                let membership_affected = route_confirmed_update_invalidation(replica, &id, dirty);
                self.states.insert(mutation_id, MutationState::Confirmed);
                self.feedback.push(FeedbackEvent::Confirmed {
                    mutation_id,
                    kind: MutationKind::Update,
                    id,
                    membership_affected,
                });
                Some(Settlement::Confirmed(arc))
            }
            Err(MutationError::Validation(errors)) => {
                replica.sync_overlay_effect(&id, remaining_overlay);
                self.states.insert(mutation_id, MutationState::RolledBack);
                self.feedback.push(FeedbackEvent::FieldValidation {
                    mutation_id,
                    kind: MutationKind::Update,
                    id: Some(id),
                    provisional_id: None,
                    errors: errors.clone(),
                    preserved_patch: Some(patch.clone()),
                });
                Some(Settlement::FieldValidation {
                    errors,
                    patch,
                    previous,
                })
            }
            Err(error) => {
                replica.sync_overlay_effect(&id, remaining_overlay);
                self.states.insert(mutation_id, MutationState::RolledBack);
                self.feedback.push(FeedbackEvent::Failed {
                    mutation_id,
                    kind: MutationKind::Update,
                    id: Some(id),
                    provisional_id: None,
                    error: error.to_string(),
                    preserved_patch: Some(patch.clone()),
                });
                Some(Settlement::Failed {
                    error,
                    patch,
                    previous,
                })
            }
        }
    }

    /// Settles an in-flight delete mutation.
    pub fn settle_delete(
        &mut self,
        replica: &mut Replica<R>,
        mutation_id: MutationId,
        result: Result<(), MutationError<R>>,
    ) -> Option<FullSettlement<R>> {
        let Some(InFlightOp::Delete { id, previous }) = self.in_flight.remove(&mutation_id) else {
            return None;
        };

        let remaining_overlay = self.overlays.remove(&id, mutation_id);
        let _promoted = self.fifo.settle(&id, mutation_id);

        match result {
            Ok(()) => {
                replica.confirm_delete(&id);
                self.states.insert(mutation_id, MutationState::Confirmed);
                self.feedback.push(FeedbackEvent::Confirmed {
                    mutation_id,
                    kind: MutationKind::Delete,
                    id: id.clone(),
                    membership_affected: true,
                });
                Some(FullSettlement::DeleteConfirmed { id })
            }
            Err(MutationError::Validation(errors)) => {
                replica.sync_overlay_effect(&id, remaining_overlay);
                self.states.insert(mutation_id, MutationState::RolledBack);
                self.feedback.push(FeedbackEvent::FieldValidation {
                    mutation_id,
                    kind: MutationKind::Delete,
                    id: Some(id),
                    provisional_id: None,
                    errors: errors.clone(),
                    preserved_patch: None,
                });
                Some(FullSettlement::FieldValidation {
                    kind: MutationKind::Delete,
                    errors,
                    patch: None,
                    previous: Some(previous),
                    provisional_id: None,
                })
            }
            Err(error) => {
                replica.sync_overlay_effect(&id, remaining_overlay);
                self.states.insert(mutation_id, MutationState::RolledBack);
                self.feedback.push(FeedbackEvent::Failed {
                    mutation_id,
                    kind: MutationKind::Delete,
                    id: Some(id),
                    provisional_id: None,
                    error: error.to_string(),
                    preserved_patch: None,
                });
                Some(FullSettlement::Failed {
                    kind: MutationKind::Delete,
                    error,
                    patch: None,
                    previous: Some(previous),
                    provisional_id: None,
                })
            }
        }
    }

    /// Settles an in-flight create mutation:
    /// - Confirmed: removes from provisional band, installs canonical record
    ///   into truth, invalidates queries (membership changed).
    /// - FieldValidation / Failed: transitions provisional band entry to error
    ///   state with preserved payload for retry or discard.
    pub fn settle_create(
        &mut self,
        replica: &mut Replica<R>,
        mutation_id: MutationId,
        result: Result<R::Record, MutationError<R>>,
    ) -> Option<FullSettlement<R>> {
        let Some(InFlightOp::Create { provisional_id }) = self.in_flight.remove(&mutation_id)
        else {
            return None;
        };

        match result {
            Ok(canonical) => {
                let id = replica.id_of(&canonical);
                replica.provisional_band_mut().remove(provisional_id);
                let arc = replica.store_mut().install_record(id.clone(), canonical);
                replica.invalidate_all();
                replica.notify_all_entries();
                self.states.insert(mutation_id, MutationState::Confirmed);
                self.feedback.push(FeedbackEvent::Confirmed {
                    mutation_id,
                    kind: MutationKind::Create,
                    id,
                    membership_affected: true,
                });
                Some(FullSettlement::CreateConfirmed {
                    provisional_id,
                    record: arc,
                })
            }
            Err(MutationError::Validation(errors)) => {
                replica.provisional_band_mut().mark_failed(
                    provisional_id,
                    "validation failed",
                    errors.clone(),
                );
                replica.notify_all_entries();
                self.states.insert(mutation_id, MutationState::RolledBack);
                self.feedback.push(FeedbackEvent::FieldValidation {
                    mutation_id,
                    kind: MutationKind::Create,
                    id: None,
                    provisional_id: Some(provisional_id),
                    errors: errors.clone(),
                    preserved_patch: None,
                });
                Some(FullSettlement::FieldValidation {
                    kind: MutationKind::Create,
                    errors,
                    patch: None,
                    previous: None,
                    provisional_id: Some(provisional_id),
                })
            }
            Err(error) => {
                let msg = error.to_string();
                replica
                    .provisional_band_mut()
                    .mark_failed(provisional_id, msg.clone(), Vec::new());
                replica.notify_all_entries();
                self.states.insert(mutation_id, MutationState::RolledBack);
                self.feedback.push(FeedbackEvent::Failed {
                    mutation_id,
                    kind: MutationKind::Create,
                    id: None,
                    provisional_id: Some(provisional_id),
                    error: msg,
                    preserved_patch: None,
                });
                Some(FullSettlement::Failed {
                    kind: MutationKind::Create,
                    error,
                    patch: None,
                    previous: None,
                    provisional_id: Some(provisional_id),
                })
            }
        }
    }

    /// Dispatches every due staged update whose undo window has elapsed, in
    /// strict per-record FIFO order (a second update on the same record awaits
    /// the first's settlement before dispatch).
    pub async fn dispatch_due<P: DataProvider>(
        &mut self,
        replica: &mut Replica<R>,
        provider: &P,
    ) -> Vec<(MutationId, Settlement<R>)> {
        let mut settlements = Vec::new();
        loop {
            let batch = self.begin_due_updates();
            if batch.is_empty() {
                break;
            }
            for envelope in batch {
                let result = provider
                    .update::<R>(envelope.id, &envelope.patch, &envelope.previous)
                    .await;
                if let Some(settlement) = self.settle_update(replica, envelope.mutation_id, result)
                {
                    settlements.push((envelope.mutation_id, settlement));
                }
            }
        }
        settlements
    }

    /// Dispatches all due creates, updates, and deletes in strict per-record
    /// FIFO order, returning their [`FullSettlement`] outcomes.
    pub async fn dispatch_due_all<P: DataProvider>(
        &mut self,
        replica: &mut Replica<R>,
        provider: &P,
    ) -> Vec<(MutationId, FullSettlement<R>)> {
        let mut settlements = Vec::new();

        // Dispatch due creates.
        let creates = self.begin_due_creates(replica);
        for (mid, provisional_id) in creates {
            let result = if let Some(entry) = replica.provisional_band().get(provisional_id) {
                provider.create::<R>(entry.payload()).await
            } else {
                continue;
            };
            if let Some(settled) = self.settle_create(replica, mid, result) {
                settlements.push((mid, settled));
            }
        }

        // Dispatch due updates & deletes in strict per-record FIFO order.
        loop {
            let next_due = self.staged.iter().find_map(|(mid, op)| {
                if self.now < op.due_at() {
                    return None;
                }
                let id = op.record_id()?;
                let eligible =
                    self.fifo.in_flight_for(id) == Some(*mid) || !self.fifo.is_in_flight(id);
                eligible.then_some((*mid, op.kind()))
            });

            let Some((_mid, kind)) = next_due else {
                break;
            };

            match kind {
                MutationKind::Update => {
                    let batch = self.begin_due_updates();
                    if batch.is_empty() {
                        break;
                    }
                    for envelope in batch {
                        let dirty = envelope.patch.dirty();
                        let result = provider
                            .update::<R>(envelope.id.clone(), &envelope.patch, &envelope.previous)
                            .await;
                        if let Some(settled) =
                            self.settle_update(replica, envelope.mutation_id, result)
                        {
                            let full = match settled {
                                Settlement::Confirmed(record) => FullSettlement::UpdateConfirmed {
                                    record,
                                    membership_affected: replica.entries().any(|(k, _)| {
                                        !(dirty & k.affected_fields()).is_empty()
                                            || k.search().is_some()
                                    }),
                                },
                                Settlement::FieldValidation {
                                    errors,
                                    patch,
                                    previous,
                                } => FullSettlement::FieldValidation {
                                    kind: MutationKind::Update,
                                    errors,
                                    patch: Some(patch),
                                    previous: Some(previous),
                                    provisional_id: None,
                                },
                                Settlement::Failed {
                                    error,
                                    patch,
                                    previous,
                                } => FullSettlement::Failed {
                                    kind: MutationKind::Update,
                                    error,
                                    patch: Some(patch),
                                    previous: Some(previous),
                                    provisional_id: None,
                                },
                            };
                            settlements.push((envelope.mutation_id, full));
                        }
                    }
                }
                MutationKind::Delete => {
                    let batch = self.begin_due_deletes();
                    if batch.is_empty() {
                        break;
                    }
                    for envelope in batch {
                        let result = provider.delete::<R>(envelope.id, &envelope.previous).await;
                        if let Some(settled) =
                            self.settle_delete(replica, envelope.mutation_id, result)
                        {
                            settlements.push((envelope.mutation_id, settled));
                        }
                    }
                }
                MutationKind::Create => break,
            }
        }

        settlements
    }
}

impl<R: Resource> Default for MutationCoordinator<R> {
    fn default() -> Self {
        Self::new(DEFAULT_UNDO_WINDOW)
    }
}

impl<R: Resource> fmt::Debug for MutationCoordinator<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MutationCoordinator")
            .field("resource", &R::KEY)
            .field("undo_window", &self.undo_window)
            .field("now", &self.now)
            .field("staged_count", &self.staged.len())
            .field("in_flight_count", &self.in_flight.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod minimal {
    use std::future::Future;
    use std::pin::pin;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};
    use std::time::Duration;

    use super::*;
    use crate::provider::{
        BulkResult, Capabilities, DataError, DataProvider, FieldIdent, FilterOp, FilterValue,
        GetListParams, GetListResult, MutationError, Query, Resource, UpdatePatch, Window,
    };
    use crate::replica::overlay::ProvisionalStatus;
    use crate::replica::{QueryKey, Replica};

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
    struct Account {
        id: u64,
        name: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[allow(dead_code)]
    enum AccountField {
        Id,
        Name,
    }

    impl FieldIdent for AccountField {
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

    struct Accounts;

    impl Resource for Accounts {
        const KEY: &'static str = "accounts";
        type Record = Account;
        type Id = u64;
        type Field = AccountField;
        type CreatePayload = String;
    }

    enum UpdateBehavior {
        ConfirmWithSuffix(&'static str),
        ValidationError(&'static str),
        Conflict,
    }

    struct TestProvider {
        update_calls: AtomicUsize,
        create_calls: AtomicUsize,
        delete_calls: AtomicUsize,
        dispatched_names: Mutex<Vec<String>>,
        behavior: Mutex<UpdateBehavior>,
        fail_create: Mutex<Option<String>>,
        fail_delete: Mutex<bool>,
    }

    impl TestProvider {
        fn new(behavior: UpdateBehavior) -> Self {
            Self {
                update_calls: AtomicUsize::new(0),
                create_calls: AtomicUsize::new(0),
                delete_calls: AtomicUsize::new(0),
                dispatched_names: Mutex::new(Vec::new()),
                behavior: Mutex::new(behavior),
                fail_create: Mutex::new(None),
                fail_delete: Mutex::new(false),
            }
        }

        fn update_calls(&self) -> usize {
            self.update_calls.load(Ordering::SeqCst)
        }
    }

    impl DataProvider for TestProvider {
        fn capabilities(&self) -> Capabilities {
            Capabilities::minimal()
        }

        fn get_list<R: Resource>(
            &self,
            _params: GetListParams<R>,
        ) -> impl Future<Output = Result<GetListResult<R>, DataError>> + Send {
            std::future::ready(Ok(GetListResult {
                items: Vec::new(),
                total: Some(0),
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

        fn create<R: Resource>(
            &self,
            payload: &R::CreatePayload,
        ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send {
            self.create_calls.fetch_add(1, Ordering::SeqCst);
            let fail = self.fail_create.lock().expect("lock").clone();
            let name: String =
                serde_json::from_value(serde_json::to_value(payload).expect("ser")).expect("de");
            let next_id = 100 + self.create_calls.load(Ordering::SeqCst) as u64;
            async move {
                if let Some(msg) = fail {
                    return Err(DataError::provider(msg).into());
                }
                let acc = Account { id: next_id, name };
                let rec =
                    serde_json::from_value(serde_json::to_value(acc).expect("ser")).expect("de");
                Ok(rec)
            }
        }

        fn update<R: Resource>(
            &self,
            _id: R::Id,
            patch: &UpdatePatch<R>,
            previous: &R::Record,
        ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send {
            self.update_calls.fetch_add(1, Ordering::SeqCst);
            if let Some(FilterValue::Text(new_name)) = patch.get_index(1) {
                self.dispatched_names
                    .lock()
                    .expect("lock")
                    .push(new_name.clone());
            }
            let outcome: Result<R::Record, Result<&'static str, ()>> =
                match &*self.behavior.lock().expect("lock") {
                    UpdateBehavior::ConfirmWithSuffix(suffix) => {
                        let mut acc: Account =
                            serde_json::from_value(serde_json::to_value(previous).expect("ser"))
                                .expect("de");
                        if let Some(FilterValue::Text(new_name)) = patch.get_index(1) {
                            acc.name = format!("{new_name}{suffix}");
                        }
                        let rec = serde_json::from_value(serde_json::to_value(acc).expect("ser"))
                            .expect("de");
                        Ok(rec)
                    }
                    UpdateBehavior::ValidationError(msg) => Err(Ok(*msg)),
                    UpdateBehavior::Conflict => Err(Err(())),
                };
            async move {
                match outcome {
                    Ok(rec) => Ok(rec),
                    Err(Ok(msg)) => Err(DataError::provider(msg).into()),
                    Err(Err(())) => Err(MutationError::Conflict),
                }
            }
        }

        fn delete<R: Resource>(
            &self,
            _id: R::Id,
            _previous: &R::Record,
        ) -> impl Future<Output = Result<(), MutationError<R>>> + Send {
            self.delete_calls.fetch_add(1, Ordering::SeqCst);
            let fail = *self.fail_delete.lock().expect("lock");
            async move {
                if fail {
                    Err(MutationError::Conflict)
                } else {
                    Ok(())
                }
            }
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

    fn seeded_replica() -> (Replica<Accounts>, QueryKey<Accounts>, Account) {
        let mut replica = Replica::<Accounts>::new(|a| a.id);
        let key = QueryKey::from_query(&Query::new());
        let original = Account {
            id: 1,
            name: "Ada".to_owned(),
        };
        let tickets = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 1 });
        replica
            .complete_fetch(
                &tickets[0],
                Ok(GetListResult {
                    items: vec![original.clone()],
                    total: Some(1),
                    next: None,
                    drifted: Vec::new(),
                }),
            )
            .expect("install");
        (replica, key, original)
    }

    #[test]
    fn revoke_within_undo_window_restores_original_and_dispatches_zero_calls() {
        let (mut replica, key, original) = seeded_replica();
        let provider = TestProvider::new(UpdateBehavior::ConfirmWithSuffix(""));
        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(5));

        let patch = UpdatePatch::<Accounts>::new()
            .with(AccountField::Name, FilterValue::Text("Grace".into()));
        let optimistic = Account {
            id: 1,
            name: "Grace".to_owned(),
        };

        let mid = coordinator.stage_update(&mut replica, 1, patch, original, optimistic);
        assert_eq!(coordinator.state(mid), Some(MutationState::Staged));
        assert!(replica.store().has_overlay(&1));
        assert_eq!(
            replica
                .entry(&key)
                .expect("entry")
                .row(0, replica.store())
                .expect("row")
                .expect("ok")
                .name,
            "Grace"
        );

        // Advance partially (still within 5s undo window) and revoke.
        coordinator.advance(Duration::from_secs(2));
        assert!(coordinator.revoke(&mut replica, mid));
        assert_eq!(coordinator.state(mid), Some(MutationState::Revoked));
        assert!(!replica.store().has_overlay(&1));
        assert_eq!(
            replica
                .entry(&key)
                .expect("entry")
                .row(0, replica.store())
                .expect("row")
                .expect("ok")
                .name,
            "Ada"
        );

        // Even after advancing past the window, nothing is dispatched.
        coordinator.advance(Duration::from_secs(10));
        let settled = block_on(coordinator.dispatch_due(&mut replica, &provider));
        assert!(settled.is_empty());
        assert_eq!(provider.update_calls(), 0);
    }

    #[test]
    fn confirm_graduates_overlay_and_installs_canonical_value() {
        let (mut replica, key, original) = seeded_replica();
        let provider = TestProvider::new(UpdateBehavior::ConfirmWithSuffix(" (canonical)"));
        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(5));

        let patch = UpdatePatch::<Accounts>::new()
            .with(AccountField::Name, FilterValue::Text("Grace".into()));
        let optimistic = Account {
            id: 1,
            name: "Grace".to_owned(),
        };

        let mid = coordinator.stage_update(&mut replica, 1, patch, original, optimistic);
        assert!(replica.store().has_overlay(&1));

        // Before window elapses, dispatch_due sends nothing.
        coordinator.advance(Duration::from_secs(4));
        assert!(block_on(coordinator.dispatch_due(&mut replica, &provider)).is_empty());
        assert_eq!(provider.update_calls(), 0);

        // Window elapses -> dispatch and confirm.
        coordinator.advance(Duration::from_secs(1));
        let settled = block_on(coordinator.dispatch_due(&mut replica, &provider));
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].0, mid);
        assert!(matches!(settled[0].1, Settlement::Confirmed(_)));
        assert_eq!(coordinator.state(mid), Some(MutationState::Confirmed));
        assert_eq!(provider.update_calls(), 1);

        // Overlay graduated and list shows canonical value.
        assert!(!replica.store().has_overlay(&1));
        assert_eq!(
            replica
                .entry(&key)
                .expect("entry")
                .row(0, replica.store())
                .expect("row")
                .expect("ok")
                .name,
            "Grace (canonical)"
        );
        // Revoke after confirmation is a no-op.
        assert!(!coordinator.revoke(&mut replica, mid));
    }

    #[test]
    fn rejection_rolls_back_overlay_and_preserves_patch() {
        let (mut replica, key, original) = seeded_replica();
        let provider = TestProvider::new(UpdateBehavior::Conflict);
        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(3));

        let patch = UpdatePatch::<Accounts>::new()
            .with(AccountField::Name, FilterValue::Text("Grace".into()));
        let optimistic = Account {
            id: 1,
            name: "Grace".to_owned(),
        };

        let mid = coordinator.stage_update(&mut replica, 1, patch, original, optimistic);
        coordinator.advance(Duration::from_secs(3));
        let settled = block_on(coordinator.dispatch_due(&mut replica, &provider));

        assert_eq!(settled.len(), 1);
        assert_eq!(coordinator.state(mid), Some(MutationState::RolledBack));
        let Settlement::Failed {
            error,
            patch: preserved,
            previous,
        } = &settled[0].1
        else {
            panic!("expected Failed settlement");
        };
        assert!(matches!(error, MutationError::Conflict));
        assert_eq!(
            preserved.get(AccountField::Name),
            Some(&FilterValue::Text("Grace".into()))
        );
        assert_eq!(previous.name, "Ada");

        // Overlay rolled back; server truth restored in list.
        assert!(!replica.store().has_overlay(&1));
        assert_eq!(
            replica
                .entry(&key)
                .expect("entry")
                .row(0, replica.store())
                .expect("row")
                .expect("ok")
                .name,
            "Ada"
        );
    }

    #[test]
    fn provider_error_also_rolls_back_overlay() {
        let (mut replica, _, original) = seeded_replica();
        let provider = TestProvider::new(UpdateBehavior::ValidationError("server error"));
        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(1));

        let patch = UpdatePatch::<Accounts>::new()
            .with(AccountField::Name, FilterValue::Text("Grace".into()));
        let optimistic = Account {
            id: 1,
            name: "Grace".to_owned(),
        };

        let mid = coordinator.stage_update(&mut replica, 1, patch, original, optimistic);
        coordinator.advance(Duration::from_secs(1));
        let settled = block_on(coordinator.dispatch_due(&mut replica, &provider));
        assert_eq!(settled.len(), 1);
        assert_eq!(coordinator.state(mid), Some(MutationState::RolledBack));
        assert!(!replica.store().has_overlay(&1));
    }

    #[test]
    fn two_staged_updates_same_record_dispatch_strictly_fifo_awaiting_settlement() {
        let (mut replica, _, original) = seeded_replica();
        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(2));

        let patch1 = UpdatePatch::<Accounts>::new()
            .with(AccountField::Name, FilterValue::Text("First".into()));
        let opt1 = Account {
            id: 1,
            name: "First".to_owned(),
        };
        let m1 = coordinator.stage_update(&mut replica, 1, patch1, original, opt1.clone());

        let patch2 = UpdatePatch::<Accounts>::new()
            .with(AccountField::Name, FilterValue::Text("Second".into()));
        let opt2 = Account {
            id: 1,
            name: "Second".to_owned(),
        };
        let m2 = coordinator.stage_update(&mut replica, 1, patch2, opt1.clone(), opt2.clone());

        // Advance past both undo windows.
        coordinator.advance(Duration::from_secs(5));

        // Step 1: only m1 may dispatch; m2 must wait for m1's settlement.
        let batch1 = coordinator.begin_due_updates();
        assert_eq!(batch1.len(), 1);
        assert_eq!(batch1[0].mutation_id, m1);
        assert_eq!(coordinator.state(m1), Some(MutationState::InFlight));
        assert_eq!(coordinator.state(m2), Some(MutationState::Staged));
        assert!(coordinator.begin_due_updates().is_empty());

        // Step 2: settle m1 -> m2 is promoted and eligible on next begin_due_updates.
        let s1 = coordinator
            .settle_update(&mut replica, m1, Ok(opt1))
            .expect("settle m1");
        assert!(matches!(s1, Settlement::Confirmed(_)));
        // m2's overlay is still active on replica!
        assert_eq!(replica.get(&1).expect("slot").expect("ok").name, "Second");

        let batch2 = coordinator.begin_due_updates();
        assert_eq!(batch2.len(), 1);
        assert_eq!(batch2[0].mutation_id, m2);
        let s2 = coordinator
            .settle_update(&mut replica, m2, Ok(opt2))
            .expect("settle m2");
        assert!(matches!(s2, Settlement::Confirmed(_)));
        assert!(!replica.store().has_overlay(&1));
        assert_eq!(replica.get(&1).expect("slot").expect("ok").name, "Second");
    }

    #[test]
    fn rejected_create_stays_in_provisional_band_in_error_state_with_retry_and_discard() {
        let (mut replica, _, _) = seeded_replica();
        let filtered_key = QueryKey::from_query(&Query::<Accounts>::new().filter(
            AccountField::Name,
            FilterOp::Eq,
            FilterValue::Text("NewCo".into()),
        ));
        let other_key = QueryKey::from_query(&Query::<Accounts>::new().filter(
            AccountField::Name,
            FilterOp::Eq,
            FilterValue::Text("Other".into()),
        ));
        let provider = TestProvider::new(UpdateBehavior::ConfirmWithSuffix(""));
        *provider.fail_create.lock().expect("lock") = Some("quota exceeded".to_owned());

        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(2));
        let (m1, pid) = coordinator.stage_create(
            &mut replica,
            "NewCo".to_owned(),
            vec![(AccountField::Name, FilterValue::Text("NewCo".into()))],
        );

        // Client-evaluated simple-predicate membership puts it in matching band only.
        assert_eq!(
            replica
                .provisional_band()
                .matching_entries(&filtered_key)
                .len(),
            1
        );
        assert_eq!(
            replica
                .provisional_band()
                .matching_entries(&other_key)
                .len(),
            0
        );

        // Undo window elapses -> dispatch fails -> band entry enters error state with payload preserved.
        coordinator.advance(Duration::from_secs(2));
        let settled = block_on(coordinator.dispatch_due_all(&mut replica, &provider));
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].0, m1);
        assert!(matches!(settled[0].1, FullSettlement::Failed { .. }));

        let entry = replica.provisional_band().get(pid).expect("still in band");
        assert!(entry.is_failed());
        assert_eq!(entry.payload(), "NewCo");
        assert!(matches!(entry.status(), ProvisionalStatus::Failed { .. }));

        // Clear error and explicitly retry -> confirms, leaves band, installs into truth.
        *provider.fail_create.lock().expect("lock") = None;
        let m2 = coordinator
            .retry_create(&mut replica, pid)
            .expect("retry staged");
        coordinator.advance(Duration::from_secs(2));
        let retry_settled = block_on(coordinator.dispatch_due_all(&mut replica, &provider));
        assert_eq!(retry_settled.len(), 1);
        assert_eq!(retry_settled[0].0, m2);
        assert!(matches!(
            retry_settled[0].1,
            FullSettlement::CreateConfirmed { .. }
        ));
        assert!(replica.provisional_band().is_empty());

        // Also verify discard removes a failed create cleanly.
        *provider.fail_create.lock().expect("lock") = Some("boom".to_owned());
        let (_, pid2) = coordinator.stage_create(
            &mut replica,
            "DiscardMe".to_owned(),
            vec![(AccountField::Name, FilterValue::Text("DiscardMe".into()))],
        );
        coordinator.advance(Duration::from_secs(2));
        let _ = block_on(coordinator.dispatch_due_all(&mut replica, &provider));
        assert!(
            replica
                .provisional_band()
                .get(pid2)
                .expect("failed")
                .is_failed()
        );
        let discarded = coordinator.discard_create(&mut replica, pid2);
        assert!(discarded.is_some());
        assert!(replica.provisional_band().is_empty());
    }

    #[test]
    fn delete_lifecycle_stages_revokes_and_rolls_back_by_subtraction() {
        let (mut replica, key, original) = seeded_replica();
        let provider = TestProvider::new(UpdateBehavior::ConfirmWithSuffix(""));
        *provider.fail_delete.lock().expect("lock") = true;
        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(3));

        // Stage delete -> hidden on read, truth intact.
        let m_revoke = coordinator.stage_delete(&mut replica, 1, original.clone());
        assert!(replica.get(&1).is_none());
        assert!(replica.get_truth(&1).is_some());

        // Revoke during undo window -> truth restored, zero dispatches.
        assert!(coordinator.revoke(&mut replica, m_revoke));
        assert_eq!(replica.get(&1).expect("restored").expect("ok").name, "Ada");

        // Stage delete -> dispatch fails -> rolled back by subtraction.
        let m_fail = coordinator.stage_delete(&mut replica, 1, original.clone());
        coordinator.advance(Duration::from_secs(3));
        let failed = block_on(coordinator.dispatch_due_all(&mut replica, &provider));
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0, m_fail);
        assert!(matches!(failed[0].1, FullSettlement::Failed { .. }));
        assert_eq!(replica.get(&1).expect("restored").expect("ok").name, "Ada");

        // Stage delete -> provider confirms -> truth removed & query invalidated.
        *provider.fail_delete.lock().expect("lock") = false;
        let gen_before = replica.entry(&key).expect("entry").generation();
        let m_ok = coordinator.stage_delete(&mut replica, 1, original);
        coordinator.advance(Duration::from_secs(3));
        let ok = block_on(coordinator.dispatch_due_all(&mut replica, &provider));
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].0, m_ok);
        assert!(matches!(ok[0].1, FullSettlement::DeleteConfirmed { id: 1 }));
        assert!(replica.get_truth(&1).is_none());
        assert!(replica.entry(&key).expect("entry").generation() > gen_before);
    }

    #[test]
    fn confirmed_update_invalidates_only_membership_affected_queries() {
        let mut replica = Replica::<Accounts>::new(|a| a.id);
        let unfiltered = QueryKey::from_query(&Query::<Accounts>::new());
        let filtered_by_name = QueryKey::from_query(&Query::<Accounts>::new().filter(
            AccountField::Name,
            FilterOp::Eq,
            FilterValue::Text("Ada".into()),
        ));
        let original = Account {
            id: 1,
            name: "Ada".to_owned(),
        };
        for key in [&unfiltered, &filtered_by_name] {
            let t = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 1 });
            replica
                .complete_fetch(
                    &t[0],
                    Ok(GetListResult {
                        items: vec![original.clone()],
                        total: Some(1),
                        next: None,
                        drifted: Vec::new(),
                    }),
                )
                .expect("install");
        }

        let gen_unfiltered = replica.entry(&unfiltered).expect("entry").generation();
        let gen_filtered = replica
            .entry(&filtered_by_name)
            .expect("entry")
            .generation();

        let provider = TestProvider::new(UpdateBehavior::ConfirmWithSuffix(""));
        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(1));
        let patch = UpdatePatch::<Accounts>::new()
            .with(AccountField::Name, FilterValue::Text("Grace".into()));
        let optimistic = Account {
            id: 1,
            name: "Grace".to_owned(),
        };
        let _ = coordinator.stage_update(&mut replica, 1, patch, original, optimistic);
        coordinator.advance(Duration::from_secs(1));
        let _ = block_on(coordinator.dispatch_due(&mut replica, &provider));

        // Filtered query touched `Name` -> invalidated (generation bumped).
        assert!(replica.entry(&filtered_by_name).expect("entry").is_stale());
        assert!(
            replica
                .entry(&filtered_by_name)
                .expect("entry")
                .generation()
                > gen_filtered
        );
        // Unfiltered query did NOT filter/sort on `Name` -> NOT invalidated!
        assert!(!replica.entry(&unfiltered).expect("entry").is_stale());
        assert_eq!(
            replica.entry(&unfiltered).expect("entry").generation(),
            gen_unfiltered
        );

        let events = coordinator.take_feedback();
        assert_eq!(events.len(), 1);
        assert!(matches!(
            events[0],
            FeedbackEvent::Confirmed {
                membership_affected: true,
                ..
            }
        ));
    }
}
