//! Settlement routing and feedback event types for the Mutation Coordinator
//! (ADR-005, CAP-019, CAP-021, CAP-022).
//!
//! - Confirmed updates graduate overlays, install canonical truth, and mark
//!   only membership/ordering-affected queries stale (display-only updates
//!   patch views in place without refetch).
//! - Confirmed creates and deletes install/remove truth and mark all queries
//!   stale.
//! - Rejections and failures roll back strictly by subtraction (overlay removal)
//!   and emit typed [`FeedbackEvent`]s with preserved input.

use std::fmt;
use std::sync::Arc;

use crate::mutation::MutationId;
use crate::provider::{FieldSet, MutationError, Resource, UpdatePatch};
use crate::replica::Replica;
use crate::replica::overlay::ProvisionalId;

/// Kind of mutation lifecycle operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MutationKind {
    /// Record creation (staged in the provisional band).
    Create,
    /// Record update (sparse patch + previous baseline).
    Update,
    /// Record deletion (confirmation-gated before staging, hidden by delete overlay).
    Delete,
}

/// Typed feedback event emitted by settlement or revocation for form and shell
/// notification routing (CAP-021, CAP-022).
pub enum FeedbackEvent<R: Resource> {
    /// Mutation confirmed by the provider.
    Confirmed {
        /// Identifier of the settled mutation.
        mutation_id: MutationId,
        /// Operation kind.
        kind: MutationKind,
        /// Canonical record id.
        id: R::Id,
        /// Whether any query entry was marked stale due to membership/ordering impact.
        membership_affected: bool,
    },
    /// Backend field-validation rejection; overlay rolled back by subtraction.
    FieldValidation {
        /// Identifier of the settled mutation.
        mutation_id: MutationId,
        /// Operation kind.
        kind: MutationKind,
        /// Target record id (for update/delete).
        id: Option<R::Id>,
        /// Provisional band id (for create).
        provisional_id: Option<ProvisionalId>,
        /// Per-field backend validation errors (override client verdicts, CAP-022).
        errors: Vec<(R::Field, String)>,
        /// Preserved sparse patch (for update).
        preserved_patch: Option<UpdatePatch<R>>,
    },
    /// Transport, conflict, permission, or provider failure; overlay rolled back
    /// by subtraction and input preserved for retry or discard (CAP-021).
    Failed {
        /// Identifier of the settled mutation.
        mutation_id: MutationId,
        /// Operation kind.
        kind: MutationKind,
        /// Target record id (for update/delete).
        id: Option<R::Id>,
        /// Provisional band id (for create).
        provisional_id: Option<ProvisionalId>,
        /// Human-readable normalized failure reason.
        error: String,
        /// Preserved sparse patch (for update).
        preserved_patch: Option<UpdatePatch<R>>,
    },
    /// Staged mutation revoked during the undo window; never dispatched.
    Revoked {
        /// Identifier of the revoked mutation.
        mutation_id: MutationId,
        /// Operation kind.
        kind: MutationKind,
        /// Target record id (for update/delete).
        id: Option<R::Id>,
        /// Provisional band id (for create).
        provisional_id: Option<ProvisionalId>,
    },
}

impl<R: Resource> fmt::Debug for FeedbackEvent<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Confirmed {
                mutation_id,
                kind,
                id,
                membership_affected,
            } => f
                .debug_struct("Confirmed")
                .field("mutation_id", mutation_id)
                .field("kind", kind)
                .field("id", id)
                .field("membership_affected", membership_affected)
                .finish(),
            Self::FieldValidation {
                mutation_id,
                kind,
                id,
                provisional_id,
                errors,
                ..
            } => f
                .debug_struct("FieldValidation")
                .field("mutation_id", mutation_id)
                .field("kind", kind)
                .field("id", id)
                .field("provisional_id", provisional_id)
                .field("errors", errors)
                .finish_non_exhaustive(),
            Self::Failed {
                mutation_id,
                kind,
                id,
                provisional_id,
                error,
                ..
            } => f
                .debug_struct("Failed")
                .field("mutation_id", mutation_id)
                .field("kind", kind)
                .field("id", id)
                .field("provisional_id", provisional_id)
                .field("error", error)
                .finish_non_exhaustive(),
            Self::Revoked {
                mutation_id,
                kind,
                id,
                provisional_id,
            } => f
                .debug_struct("Revoked")
                .field("mutation_id", mutation_id)
                .field("kind", kind)
                .field("id", id)
                .field("provisional_id", provisional_id)
                .finish(),
        }
    }
}

/// Full settlement outcome across create, update, and delete mutations.
pub enum FullSettlement<R: Resource> {
    /// Update confirmed; canonical truth installed.
    UpdateConfirmed {
        /// Canonical record returned by the provider.
        record: Arc<R::Record>,
        /// Whether any query entry was invalidated due to filter/sort/search impact.
        membership_affected: bool,
    },
    /// Create confirmed; removed from provisional band and installed into truth.
    CreateConfirmed {
        /// Former provisional band identifier.
        provisional_id: ProvisionalId,
        /// Canonical record returned by the provider.
        record: Arc<R::Record>,
    },
    /// Delete confirmed; canonical truth removed and queries invalidated.
    DeleteConfirmed {
        /// Deleted record id.
        id: R::Id,
    },
    /// Backend field-validation failure; overlay rolled back by subtraction.
    FieldValidation {
        /// Operation kind.
        kind: MutationKind,
        /// Typed per-field backend errors.
        errors: Vec<(R::Field, String)>,
        /// Preserved sparse patch (for updates).
        patch: Option<UpdatePatch<R>>,
        /// Baseline record (for updates/deletes).
        previous: Option<R::Record>,
        /// Provisional band id (for creates, now in error state).
        provisional_id: Option<ProvisionalId>,
    },
    /// Non-validation rejection or transport failure; overlay rolled back by
    /// subtraction and input preserved for retry or discard.
    Failed {
        /// Operation kind.
        kind: MutationKind,
        /// Normalized provider error.
        error: MutationError<R>,
        /// Preserved sparse patch (for updates).
        patch: Option<UpdatePatch<R>>,
        /// Baseline record (for updates/deletes).
        previous: Option<R::Record>,
        /// Provisional band id (for creates, now in error state).
        provisional_id: Option<ProvisionalId>,
    },
}

impl<R: Resource> fmt::Debug for FullSettlement<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UpdateConfirmed {
                membership_affected,
                ..
            } => f
                .debug_struct("UpdateConfirmed")
                .field("resource", &R::KEY)
                .field("membership_affected", membership_affected)
                .finish_non_exhaustive(),
            Self::CreateConfirmed { provisional_id, .. } => f
                .debug_struct("CreateConfirmed")
                .field("resource", &R::KEY)
                .field("provisional_id", provisional_id)
                .finish_non_exhaustive(),
            Self::DeleteConfirmed { id } => f
                .debug_struct("DeleteConfirmed")
                .field("resource", &R::KEY)
                .field("id", id)
                .finish(),
            Self::FieldValidation {
                kind,
                errors,
                provisional_id,
                ..
            } => f
                .debug_struct("FieldValidation")
                .field("kind", kind)
                .field("errors", errors)
                .field("provisional_id", provisional_id)
                .finish_non_exhaustive(),
            Self::Failed {
                kind,
                error,
                provisional_id,
                ..
            } => f
                .debug_struct("Failed")
                .field("kind", kind)
                .field("error", error)
                .field("provisional_id", provisional_id)
                .finish_non_exhaustive(),
        }
    }
}

/// Applies field-aware invalidation for a confirmed update whose dirty fields
/// are `dirty_fields`:
/// - Entries whose filter/sort fields intersect `dirty_fields` (or that carry a
///   free-text search term) are marked stale and have their generation bumped.
/// - Entries unaffected in membership/ordering patch their memoized view in
///   place without bumping generation.
///
/// Returns `true` if at least one query entry was marked stale.
pub fn route_confirmed_update_invalidation<R: Resource>(
    replica: &mut Replica<R>,
    id: &R::Id,
    dirty_fields: FieldSet<R::Field>,
) -> bool {
    let mut membership_affected = false;
    let affected_keys: Vec<_> = replica
        .entries()
        .filter_map(|(key, _)| {
            let touches_filter_or_sort = !(dirty_fields & key.affected_fields()).is_empty();
            let has_search = key.search().is_some();
            (touches_filter_or_sort || has_search).then(|| key.clone())
        })
        .collect();

    for key in &affected_keys {
        if replica.invalidate_entry(key).is_some() {
            membership_affected = true;
        }
    }

    // Patch unaffected entries in place (no generation bump, no refetch).
    let unaffected_keys: Vec<_> = replica
        .entries()
        .filter(|(key, _)| !affected_keys.contains(key))
        .map(|(key, _)| key.clone())
        .collect();

    for key in unaffected_keys {
        replica.patch_entry_in_place(&key, id);
    }

    membership_affected
}
