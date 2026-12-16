//! Normalized immutable record store (ADR-005, CAP-010).
//!
//! Server truth is stored as `HashMap<R::Id, Result<Arc<R::Record>, DriftError>>`:
//! - Installs are atomic pointer swaps of an `Arc<R::Record>` (bare LWW).
//! - Consumers never receive mutable access to a stored record; records are
//!   immutable by contract.
//! - Deserialization or schema-drift failures are stored as contained
//!   per-record [`DriftError`] faults without affecting sibling records.
//! - Read-time optimistic overlays sit in a separate layer; removing an overlay
//!   restores pure server truth by subtraction.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use crate::provider::{DriftedRow, Resource};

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

impl<R: Resource> From<DriftedRow<R>> for DriftError {
    fn from(row: DriftedRow<R>) -> Self {
        match row.field {
            Some(field) => Self::on_field(field, row.message),
            None => Self::new(row.message),
        }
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
/// A read-time pending overlay layer holds optimistic updates and pending
/// deletes by id; removing an overlay restores server truth by subtraction.
pub struct RecordStore<R: Resource> {
    truth: HashMap<R::Id, RecordSlot<R>>,
    overlays: HashMap<R::Id, Arc<R::Record>>,
    hidden_deletes: HashSet<R::Id>,
    revision: u64,
    record_revisions: HashMap<R::Id, u64>,
}

impl<R: Resource> RecordStore<R> {
    /// Creates an empty record store.
    #[must_use]
    pub fn new() -> Self {
        Self {
            truth: HashMap::new(),
            overlays: HashMap::new(),
            hidden_deletes: HashSet::new(),
            revision: 0,
            record_revisions: HashMap::new(),
        }
    }

    fn bump_revision(&mut self, id: &R::Id) -> u64 {
        self.revision = self.revision.saturating_add(1);
        self.record_revisions.insert(id.clone(), self.revision);
        self.revision
    }

    /// Monotonic store revision incremented on every truth or overlay change.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Last store revision at which `id` was modified (truth or overlay).
    #[must_use]
    pub fn record_revision(&self, id: &R::Id) -> Option<u64> {
        self.record_revisions.get(id).copied()
    }

    /// Installs canonical server truth for `id` via pointer swap of an `Arc`,
    /// returning a handle to the installed immutable record.
    pub fn install_record(&mut self, id: R::Id, record: R::Record) -> Arc<R::Record> {
        self.install_arc(id, Arc::new(record))
    }

    /// Installs an already-`Arc`-wrapped canonical record via pointer swap
    /// without cloning the underlying record (ADR-005 LWW).
    pub fn install_arc(&mut self, id: R::Id, record: Arc<R::Record>) -> Arc<R::Record> {
        self.bump_revision(&id);
        self.truth.insert(id, Ok(Arc::clone(&record)));
        record
    }

    /// Installs a contained per-record [`DriftError`] for `id`.
    pub fn install_drift(&mut self, id: R::Id, error: DriftError) {
        self.bump_revision(&id);
        self.truth.insert(id, Err(error));
    }

    /// Installs either a canonical record or a contained [`DriftError`] slot.
    pub fn install_slot(&mut self, id: R::Id, slot: RecordSlot<R>) {
        self.bump_revision(&id);
        self.truth.insert(id, slot);
    }

    /// Removes canonical server truth for `id` (e.g. confirmed delete or
    /// change-feed delete). Sibling records are unaffected.
    pub fn remove_truth(&mut self, id: &R::Id) -> Option<RecordSlot<R>> {
        let removed = self.truth.remove(id);
        if removed.is_some() {
            self.bump_revision(id);
        }
        removed
    }

    /// Whether canonical server truth currently contains an entry (record or
    /// drift fault) for `id`.
    #[must_use]
    pub fn contains_truth(&self, id: &R::Id) -> bool {
        self.truth.contains_key(id)
    }

    /// Reads the canonical server truth slot for `id`, ignoring any pending overlay.
    #[must_use]
    pub fn get_truth(&self, id: &R::Id) -> Option<&RecordSlot<R>> {
        self.truth.get(id)
    }

    /// Reads the effective record for `id`:
    /// - `None` if `id` is hidden by a pending delete overlay.
    /// - The staged update overlay if present.
    /// - Otherwise the canonical server truth slot.
    #[must_use]
    pub fn get(&self, id: &R::Id) -> Option<RecordSlot<R>> {
        if self.hidden_deletes.contains(id) {
            return None;
        }
        if let Some(overlay) = self.overlays.get(id) {
            return Some(Ok(Arc::clone(overlay)));
        }
        self.truth.get(id).cloned()
    }

    /// Stages an optimistic overlay for `id`, immediately visible via [`Self::get`].
    pub fn stage_overlay(&mut self, id: R::Id, record: R::Record) -> Arc<R::Record> {
        self.stage_overlay_arc(id, Arc::new(record))
    }

    /// Stages an already-`Arc`-wrapped optimistic overlay for `id`.
    pub fn stage_overlay_arc(&mut self, id: R::Id, record: Arc<R::Record>) -> Arc<R::Record> {
        self.hidden_deletes.remove(&id);
        self.bump_revision(&id);
        self.overlays.insert(id, Arc::clone(&record));
        record
    }

    /// Removes any staged overlay for `id`, restoring server truth by subtraction.
    pub fn clear_overlay(&mut self, id: &R::Id) -> Option<Arc<R::Record>> {
        let removed = self.overlays.remove(id);
        if removed.is_some() {
            self.bump_revision(id);
        }
        removed
    }

    /// Marks `id` as optimistically deleted (hidden on read) without modifying
    /// canonical server truth.
    pub fn stage_delete_overlay(&mut self, id: R::Id) -> bool {
        self.overlays.remove(&id);
        if self.hidden_deletes.contains(&id) {
            return false;
        }
        self.bump_revision(&id);
        self.hidden_deletes.insert(id)
    }

    /// Clears a pending delete overlay for `id`, restoring server truth by
    /// subtraction.
    pub fn clear_delete_overlay(&mut self, id: &R::Id) -> bool {
        let removed = self.hidden_deletes.remove(id);
        if removed {
            self.bump_revision(id);
        }
        removed
    }

    /// Whether `id` currently has a staged optimistic update overlay.
    #[must_use]
    pub fn has_overlay(&self, id: &R::Id) -> bool {
        self.overlays.contains_key(id)
    }

    /// Whether `id` is currently hidden by a staged delete overlay.
    #[must_use]
    pub fn is_deleted_overlay(&self, id: &R::Id) -> bool {
        self.hidden_deletes.contains(id)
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

    /// Iterator over all ids currently installed in server truth.
    pub fn truth_ids(&self) -> impl Iterator<Item = &R::Id> {
        self.truth.keys()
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
            .field("hidden_delete_count", &self.hidden_deletes.len())
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::FieldIdent;

    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct Widget {
        id: u64,
        label: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[allow(dead_code)]
    enum WidgetField {
        Id,
        Label,
    }

    impl FieldIdent for WidgetField {
        const COUNT: usize = 2;

        fn index(self) -> usize {
            self as usize
        }

        fn name(self) -> &'static str {
            match self {
                Self::Id => "id",
                Self::Label => "label",
            }
        }
    }

    struct Widgets;

    impl Resource for Widgets {
        const KEY: &'static str = "widgets";
        type Record = Widget;
        type Id = u64;
        type Field = WidgetField;
        type CreatePayload = String;
    }

    #[test]
    fn pointer_swap_install_updates_both_snapshots_without_cloning() {
        let mut store = RecordStore::<Widgets>::new();
        let v1 = store.install_record(
            1,
            Widget {
                id: 1,
                label: "v1".to_owned(),
            },
        );
        let snap_a = store.get(&1).expect("present").expect("ok");
        let snap_b = store.get(&1).expect("present").expect("ok");
        assert!(Arc::ptr_eq(&v1, &snap_a));
        assert!(Arc::ptr_eq(&snap_a, &snap_b));

        // Pointer-swap a new Arc version (LWW).
        let v2_arc = Arc::new(Widget {
            id: 1,
            label: "v2".to_owned(),
        });
        let installed = store.install_arc(1, Arc::clone(&v2_arc));
        assert!(Arc::ptr_eq(&installed, &v2_arc));

        // Both subsequent reads see the exact new Arc pointer; old snapshots
        // remain immutable and untouched.
        let next_a = store.get(&1).expect("present").expect("ok");
        let next_b = store.get(&1).expect("present").expect("ok");
        assert!(Arc::ptr_eq(&next_a, &v2_arc));
        assert!(Arc::ptr_eq(&next_b, &v2_arc));
        assert_eq!(snap_a.label, "v1");
        assert_eq!(next_a.label, "v2");
    }

    #[test]
    fn per_record_drift_is_contained_and_siblings_are_unaffected() {
        let mut store = RecordStore::<Widgets>::new();
        store.install_record(
            1,
            Widget {
                id: 1,
                label: "alpha".to_owned(),
            },
        );
        store.install_drift(2, DriftError::on_field("label", "missing required string"));
        store.install_record(
            3,
            Widget {
                id: 3,
                label: "gamma".to_owned(),
            },
        );

        assert_eq!(store.len(), 3);
        assert_eq!(store.get(&1).expect("id 1").expect("ok").label, "alpha");
        let drift = store.get(&2).expect("id 2").expect_err("drift");
        assert_eq!(drift.field(), Some("label"));
        assert_eq!(drift.message(), "missing required string");
        assert_eq!(store.get(&3).expect("id 3").expect("ok").label, "gamma");

        // Subsequent valid LWW install heals the drifted slot.
        store.install_record(
            2,
            Widget {
                id: 2,
                label: "healed".to_owned(),
            },
        );
        assert_eq!(
            store.get(&2).expect("id 2").expect("healed").label,
            "healed"
        );
    }

    #[test]
    fn overlay_and_delete_overlay_never_mutate_canonical_truth() {
        let mut store = RecordStore::<Widgets>::new();
        let truth = store.install_record(
            7,
            Widget {
                id: 7,
                label: "truth".to_owned(),
            },
        );

        let overlay = store.stage_overlay(
            7,
            Widget {
                id: 7,
                label: "staged".to_owned(),
            },
        );
        assert!(store.has_overlay(&7));
        assert!(Arc::ptr_eq(
            &store.get(&7).expect("overlay").expect("ok"),
            &overlay
        ));
        assert!(Arc::ptr_eq(
            store.get_truth(&7).expect("truth").as_ref().expect("ok"),
            &truth
        ));

        // Subtraction rollback restores exact original truth Arc.
        store.clear_overlay(&7);
        assert!(!store.has_overlay(&7));
        assert!(Arc::ptr_eq(
            &store.get(&7).expect("restored").expect("ok"),
            &truth
        ));

        // Delete overlay hides record on read while keeping truth intact.
        assert!(store.stage_delete_overlay(7));
        assert!(store.is_deleted_overlay(&7));
        assert!(store.get(&7).is_none());
        assert!(store.get_truth(&7).is_some());

        // Clearing delete overlay restores truth by subtraction.
        assert!(store.clear_delete_overlay(&7));
        assert!(Arc::ptr_eq(
            &store.get(&7).expect("restored").expect("ok"),
            &truth
        ));
    }

    #[test]
    fn remove_truth_only_removes_target_record() {
        let mut store = RecordStore::<Widgets>::new();
        store.install_record(
            1,
            Widget {
                id: 1,
                label: "one".to_owned(),
            },
        );
        store.install_record(
            2,
            Widget {
                id: 2,
                label: "two".to_owned(),
            },
        );

        let removed = store.remove_truth(&1);
        assert!(removed.is_some());
        assert!(!store.contains_truth(&1));
        assert!(store.contains_truth(&2));
        assert_eq!(store.len(), 1);
    }
}
