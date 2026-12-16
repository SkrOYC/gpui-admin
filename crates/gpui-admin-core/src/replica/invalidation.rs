//! Field-aware invalidation for Resource Replicas (GA-D004, ADR-005).
//!
//! Diffs a changed record's fields (`FieldSet` bitwise AND) against each
//! [`QueryEntry`](crate::replica::entry::QueryEntry)'s filter and sort
//! field-set:
//! - Filter/sort touch, search query, create, or delete → mark stale + bump
//!   generation (triggers refetch).
//! - Display-only field change → patch memoized view in place, no refetch, no
//!   generation bump.
//! - Missing old-row data → degrade to coarse per-resource invalidation
//!   (always a correct fallback).

use std::fmt;

use crate::provider::{FieldIdent, FieldSet, FilterValue, Resource};
use crate::replica::Replica;
use crate::replica::entry::{QueryEntry, QueryKey};

/// Classification of how a [`ChangeEvent`] affects a single [`QueryEntry`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InvalidationDecision {
    /// Entry membership or ordering may have changed; mark stale, bump
    /// generation, and refetch.
    Refetch,
    /// Only display fields changed on a record present in this entry; patch
    /// the memoized view in place without refetching.
    PatchInPlace,
    /// Entry is unaffected by this change.
    NoOp,
}

/// Description of a data change routed into invalidation.
pub enum ChangeEvent<R: Resource> {
    /// An existing record was updated. `changed_fields: None` means old-row
    /// data was unavailable and forces the coarse per-resource fallback.
    Updated {
        /// Identity of the updated record.
        id: R::Id,
        /// Exact set of fields whose values changed, or `None` for coarse fallback.
        changed_fields: Option<FieldSet<R::Field>>,
    },
    /// A new record was created (membership may change for any query).
    Created {
        /// Identity of the created record.
        id: R::Id,
    },
    /// An existing record was deleted (membership may change for any query).
    Deleted {
        /// Identity of the deleted record.
        id: R::Id,
    },
    /// Coarse resource-wide invalidation (e.g. reconnect or unknown diff).
    Coarse,
}

impl<R: Resource> fmt::Debug for ChangeEvent<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Updated { id, changed_fields } => f
                .debug_struct("Updated")
                .field("id", id)
                .field("changed_fields", changed_fields)
                .finish(),
            Self::Created { id } => f.debug_struct("Created").field("id", id).finish(),
            Self::Deleted { id } => f.debug_struct("Deleted").field("id", id).finish(),
            Self::Coarse => f.write_str("Coarse"),
        }
    }
}

/// Outcome of running invalidation across a [`Replica`].
pub struct InvalidationReport<R: Resource> {
    /// Entries marked stale (generation bumped) that must refetch if observed.
    pub refetch: Vec<QueryKey<R>>,
    /// Entries whose memoized views were patched in place without refetching.
    pub patched_in_place: Vec<QueryKey<R>>,
}

impl<R: Resource> InvalidationReport<R> {
    /// Creates an empty invalidation report.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            refetch: Vec::new(),
            patched_in_place: Vec::new(),
        }
    }
}

impl<R: Resource> Default for InvalidationReport<R> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<R: Resource> fmt::Debug for InvalidationReport<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InvalidationReport")
            .field("refetch", &self.refetch)
            .field("patched_in_place", &self.patched_in_place)
            .finish()
    }
}

/// Computes the exact [`FieldSet`] of fields whose values differ between `old`
/// and `new`.
#[must_use]
pub fn diff_fields<T, F: FieldIdent>(
    old: &T,
    new: &T,
    fields: &[F],
    get_field: fn(&T, F) -> FilterValue,
) -> FieldSet<F> {
    let mut changed = FieldSet::empty();
    for &field in fields {
        if get_field(old, field) != get_field(new, field) {
            changed.insert(field);
        }
    }
    changed
}

/// Classifies how `event` affects `entry` using a single `FieldSet` bitwise AND
/// when fine-grained diff data is available, falling back to coarse
/// invalidation whenever old-row data is absent.
#[must_use]
pub fn classify_entry<R: Resource>(
    entry: &QueryEntry<R>,
    event: &ChangeEvent<R>,
) -> InvalidationDecision {
    match event {
        ChangeEvent::Created { .. } | ChangeEvent::Deleted { .. } | ChangeEvent::Coarse => {
            InvalidationDecision::Refetch
        }
        ChangeEvent::Updated {
            changed_fields: None,
            ..
        } => InvalidationDecision::Refetch,
        ChangeEvent::Updated {
            id,
            changed_fields: Some(changed),
        } => {
            if changed.is_empty() {
                return InvalidationDecision::NoOp;
            }
            if entry.key().search().is_some() {
                return InvalidationDecision::Refetch;
            }
            if !(*changed & entry.key().affected_fields()).is_empty() {
                return InvalidationDecision::Refetch;
            }
            if entry.contains_record_id(id) {
                InvalidationDecision::PatchInPlace
            } else {
                InvalidationDecision::NoOp
            }
        }
    }
}

/// Applies field-aware invalidation across every query entry in `replica`.
///
/// Assumes the updated/created/deleted record has already been installed into
/// (or removed from) `replica.store()`.
pub fn apply_invalidation<R: Resource>(
    replica: &mut Replica<R>,
    event: &ChangeEvent<R>,
) -> InvalidationReport<R> {
    let plan: Vec<(QueryKey<R>, InvalidationDecision)> = replica
        .entries()
        .map(|(key, entry)| (key.clone(), classify_entry(entry, event)))
        .collect();

    let mut report = InvalidationReport::empty();
    let patch_id = match event {
        ChangeEvent::Updated { id, .. } => Some(id),
        ChangeEvent::Created { .. } | ChangeEvent::Deleted { .. } | ChangeEvent::Coarse => None,
    };

    for (key, decision) in plan {
        match decision {
            InvalidationDecision::Refetch => {
                if replica.invalidate_entry(&key).is_some() {
                    report.refetch.push(key);
                }
            }
            InvalidationDecision::PatchInPlace => {
                if let Some(id) = patch_id
                    && replica.patch_entry_in_place(&key, id)
                {
                    report.patched_in_place.push(key);
                }
            }
            InvalidationDecision::NoOp => {}
        }
    }

    report
}

/// Coarse per-resource invalidation fallback: marks every query entry in
/// `replica` stale and bumps its generation.
pub fn apply_coarse_invalidation<R: Resource>(replica: &mut Replica<R>) -> InvalidationReport<R> {
    apply_invalidation(replica, &ChangeEvent::Coarse)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{
        FieldIdent, FilterOp, FilterValue, GetListResult, Query, SortDir, Window,
    };

    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct Ticket {
        id: u64,
        title: String,
        status: String,
        priority: i64,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum TicketField {
        Id,
        Title,
        Status,
        Priority,
    }

    impl TicketField {
        const ALL: [Self; 4] = [Self::Id, Self::Title, Self::Status, Self::Priority];
    }

    impl FieldIdent for TicketField {
        const COUNT: usize = 4;

        fn index(self) -> usize {
            self as usize
        }

        fn name(self) -> &'static str {
            match self {
                Self::Id => "id",
                Self::Title => "title",
                Self::Status => "status",
                Self::Priority => "priority",
            }
        }
    }

    struct Tickets;

    impl Resource for Tickets {
        const KEY: &'static str = "tickets";
        type Record = Ticket;
        type Id = u64;
        type Field = TicketField;
        type CreatePayload = String;
    }

    fn get_ticket_field(t: &Ticket, field: TicketField) -> FilterValue {
        match field {
            TicketField::Id => FilterValue::I64(t.id.cast_signed()),
            TicketField::Title => FilterValue::Text(t.title.clone()),
            TicketField::Status => FilterValue::Text(t.status.clone()),
            TicketField::Priority => FilterValue::I64(t.priority),
        }
    }

    fn seeded_replica() -> (
        Replica<Tickets>,
        QueryKey<Tickets>,
        QueryKey<Tickets>,
        Ticket,
    ) {
        let mut replica = Replica::<Tickets>::new(|t| t.id);
        let filtered_status = QueryKey::from_query(&Query::<Tickets>::new().filter(
            TicketField::Status,
            FilterOp::Eq,
            FilterValue::Text("open".into()),
        ));
        let sorted_priority = QueryKey::from_query(
            &Query::<Tickets>::new().sort_by(TicketField::Priority, SortDir::Desc),
        );

        let initial = Ticket {
            id: 1,
            title: "Original".to_owned(),
            status: "open".to_owned(),
            priority: 1,
        };

        for key in [&filtered_status, &sorted_priority] {
            let t = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 1 });
            replica
                .complete_fetch(
                    &t[0],
                    Ok(GetListResult {
                        items: vec![initial.clone()],
                        total: Some(1),
                        next: None,
                        drifted: Vec::new(),
                    }),
                )
                .expect("install");
            // Warm the memoized view so we can observe in-place patching.
            let _ = replica.memoized_view(key);
        }

        (replica, filtered_status, sorted_priority, initial)
    }

    #[test]
    fn display_only_change_patches_in_place_without_refetch() {
        let (mut replica, filtered_status, sorted_priority, old) = seeded_replica();
        let gen_status = replica.entry(&filtered_status).expect("entry").generation();
        let gen_sort = replica.entry(&sorted_priority).expect("entry").generation();
        let rebuilds_before = replica
            .entry(&filtered_status)
            .expect("entry")
            .view_rebuild_count();

        let updated = Ticket {
            title: "Renamed".to_owned(),
            ..old.clone()
        };
        let changed = diff_fields(&old, &updated, &TicketField::ALL, get_ticket_field);
        assert_eq!(changed, [TicketField::Title].into_iter().collect());

        replica.store_mut().install_record(1, updated);
        let report = apply_invalidation(
            &mut replica,
            &ChangeEvent::Updated {
                id: 1,
                changed_fields: Some(changed),
            },
        );

        assert_eq!(report.refetch.len(), 0);
        assert_eq!(report.patched_in_place.len(), 2);
        assert!(!replica.entry(&filtered_status).expect("entry").is_stale());
        assert_eq!(
            replica.entry(&filtered_status).expect("entry").generation(),
            gen_status
        );
        assert_eq!(
            replica.entry(&sorted_priority).expect("entry").generation(),
            gen_sort
        );
        // Patched in place without full rebuild.
        assert_eq!(
            replica
                .entry(&filtered_status)
                .expect("entry")
                .view_rebuild_count(),
            rebuilds_before
        );
        assert_eq!(
            replica
                .entry(&filtered_status)
                .expect("entry")
                .row(0, replica.store())
                .expect("row")
                .expect("ok")
                .title,
            "Renamed"
        );
    }

    #[test]
    fn filter_or_sort_field_change_marks_only_affected_entry_stale() {
        let (mut replica, filtered_status, sorted_priority, old) = seeded_replica();
        let gen_status = replica.entry(&filtered_status).expect("entry").generation();
        let gen_sort = replica.entry(&sorted_priority).expect("entry").generation();

        let updated = Ticket {
            status: "closed".to_owned(),
            ..old.clone()
        };
        let changed = diff_fields(&old, &updated, &TicketField::ALL, get_ticket_field);
        replica.store_mut().install_record(1, updated);

        let report = apply_invalidation(
            &mut replica,
            &ChangeEvent::Updated {
                id: 1,
                changed_fields: Some(changed),
            },
        );

        assert_eq!(report.refetch, vec![filtered_status.clone()]);
        assert_eq!(report.patched_in_place, vec![sorted_priority.clone()]);
        assert!(replica.entry(&filtered_status).expect("entry").is_stale());
        assert!(replica.entry(&filtered_status).expect("entry").generation() > gen_status);
        assert!(!replica.entry(&sorted_priority).expect("entry").is_stale());
        assert_eq!(
            replica.entry(&sorted_priority).expect("entry").generation(),
            gen_sort
        );
    }

    #[test]
    fn missing_old_row_degrades_to_coarse_invalidation() {
        let (mut replica, filtered_status, sorted_priority, _) = seeded_replica();

        let report = apply_invalidation(
            &mut replica,
            &ChangeEvent::Updated {
                id: 1,
                changed_fields: None,
            },
        );

        assert_eq!(report.refetch.len(), 2);
        assert_eq!(report.patched_in_place.len(), 0);
        assert!(replica.entry(&filtered_status).expect("entry").is_stale());
        assert!(replica.entry(&sorted_priority).expect("entry").is_stale());
    }

    #[test]
    fn create_and_delete_always_invalidate_entries() {
        let (mut replica, filtered_status, sorted_priority, _) = seeded_replica();
        let report = apply_invalidation(&mut replica, &ChangeEvent::Created { id: 99 });
        assert_eq!(report.refetch.len(), 2);
        assert!(replica.entry(&filtered_status).expect("entry").is_stale());
        assert!(replica.entry(&sorted_priority).expect("entry").is_stale());
    }
}
