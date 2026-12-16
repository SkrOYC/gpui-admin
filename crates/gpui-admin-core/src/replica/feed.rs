//! Change-feed reconciliation and reconnect/recovery staleness pass
//! (GA-D006, ADR-005, resilience.md).
//!
//! Delivery contract: **at-least-once, unordered**.
//! - Upserts perform bare last-write-wins (LWW) `Arc` pointer-swap installs
//!   into the normalized [`RecordStore`](crate::replica::RecordStore) and route
//!   through field-aware invalidation (degrading to coarse invalidation when
//!   old-row data or a field extractor is unavailable).
//! - Duplicate and reordered deliveries are absorbed idempotently.
//! - Any feed interruption or `unreachable -> healthy` recovery runs the same
//!   global staleness pass: every warm replica's queries are marked stale
//!   (generation bumped, in-flight tasks dropped) and observed queries are
//!   returned for background refetch.

use std::fmt;

use crate::provider::{FeedEvent, FilterValue, Resource};
use crate::replica::Replica;
use crate::replica::entry::QueryKey;
use crate::replica::freshness::FreshnessTracker;
use crate::replica::invalidation::{
    ChangeEvent, InvalidationReport, apply_invalidation, diff_fields,
};

/// Field-value extractor used by [`FeedReconciler`] for fine-grained diffs.
pub type FieldGetter<R> = fn(&<R as Resource>::Record, <R as Resource>::Field) -> FilterValue;

/// Reconciles at-least-once, unordered [`FeedEvent`]s into a [`Replica`] via
/// bare LWW installs and field-aware invalidation (ADR-005, GA-D006).
pub struct FeedReconciler<R: Resource> {
    fields: Option<&'static [R::Field]>,
    get_field: Option<FieldGetter<R>>,
}

impl<R: Resource> FeedReconciler<R> {
    /// Creates a reconciler that degrades updates to coarse per-resource
    /// invalidation (always a correct fallback).
    #[must_use]
    pub const fn coarse() -> Self {
        Self {
            fields: None,
            get_field: None,
        }
    }

    /// Creates a reconciler with a typed field extractor enabling fine-grained
    /// `FieldSet` AND invalidation on updates when old-row truth is present.
    #[must_use]
    pub const fn with_field_diff(fields: &'static [R::Field], get_field: FieldGetter<R>) -> Self {
        Self {
            fields: Some(fields),
            get_field: Some(get_field),
        }
    }

    /// Reconciles a single [`FeedEvent`] into `replica` via bare LWW install
    /// and routes the change through invalidation.
    pub fn reconcile(
        &self,
        replica: &mut Replica<R>,
        event: FeedEvent<R>,
    ) -> InvalidationReport<R> {
        match event {
            FeedEvent::Upserted(record) => {
                let id = replica.id_of(&record);
                let change = match replica.store().get_truth(&id) {
                    Some(Ok(existing)) => {
                        if let (Some(fields), Some(get_field)) = (self.fields, self.get_field) {
                            let changed =
                                diff_fields(existing.as_ref(), &record, fields, get_field);
                            ChangeEvent::Updated {
                                id: id.clone(),
                                changed_fields: Some(changed),
                            }
                        } else {
                            ChangeEvent::Updated {
                                id: id.clone(),
                                changed_fields: None,
                            }
                        }
                    }
                    Some(Err(_)) => ChangeEvent::Updated {
                        id: id.clone(),
                        changed_fields: None,
                    },
                    None => ChangeEvent::Created { id: id.clone() },
                };

                // Bare LWW pointer-swap install into canonical truth.
                replica.store_mut().install_record(id, record);
                apply_invalidation(replica, &change)
            }
            FeedEvent::Deleted(id) => {
                let existed = replica.store_mut().remove_truth(&id).is_some();
                if existed {
                    apply_invalidation(replica, &ChangeEvent::Deleted { id })
                } else {
                    // Duplicate delete of an already-absent record is an
                    // idempotent no-op.
                    InvalidationReport::empty()
                }
            }
        }
    }

    /// Reconciles a batch of [`FeedEvent`]s in arrival order.
    pub fn reconcile_batch(
        &self,
        replica: &mut Replica<R>,
        events: impl IntoIterator<Item = FeedEvent<R>>,
    ) -> Vec<InvalidationReport<R>> {
        events
            .into_iter()
            .map(|event| self.reconcile(replica, event))
            .collect()
    }
}

impl<R: Resource> Default for FeedReconciler<R> {
    fn default() -> Self {
        Self::coarse()
    }
}

impl<R: Resource> fmt::Debug for FeedReconciler<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FeedReconciler")
            .field("resource", &R::KEY)
            .field("fine_grained", &self.fields.is_some())
            .finish_non_exhaustive()
    }
}

/// Global staleness pass executed on feed disconnect/reconnect: marks every
/// query entry on a warm `replica` stale (bumping generations and cancelling
/// in-flight tasks) and returns all currently observed keys that must refetch.
pub fn mark_stale_on_feed_reconnect<R: Resource>(
    replica: &mut Replica<R>,
    freshness: &FreshnessTracker<R>,
) -> Vec<QueryKey<R>> {
    replica.invalidate_all();
    freshness.observed_keys(replica)
}

/// Global staleness pass executed on `unreachable -> healthy` connectivity
/// recovery. Reuses the exact same rule as [`mark_stale_on_feed_reconnect`]
/// (`resilience.md`).
pub fn mark_stale_on_connectivity_recovery<R: Resource>(
    replica: &mut Replica<R>,
    freshness: &FreshnessTracker<R>,
) -> Vec<QueryKey<R>> {
    mark_stale_on_feed_reconnect(replica, freshness)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::provider::{FieldIdent, FilterOp, GetListResult, Query, Window};

    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct Item {
        id: u64,
        name: String,
        status: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum ItemField {
        Id,
        Name,
        Status,
    }

    impl ItemField {
        const ALL: [Self; 3] = [Self::Id, Self::Name, Self::Status];
    }

    impl FieldIdent for ItemField {
        const COUNT: usize = 3;

        fn index(self) -> usize {
            self as usize
        }

        fn name(self) -> &'static str {
            match self {
                Self::Id => "id",
                Self::Name => "name",
                Self::Status => "status",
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

    fn get_item_field(item: &Item, field: ItemField) -> FilterValue {
        match field {
            ItemField::Id => FilterValue::I64(item.id.cast_signed()),
            ItemField::Name => FilterValue::Text(item.name.clone()),
            ItemField::Status => FilterValue::Text(item.status.clone()),
        }
    }

    #[test]
    fn duplicate_upsert_and_out_of_order_delete_converge_to_identical_store_state() {
        let reconciler = FeedReconciler::<Items>::with_field_diff(&ItemField::ALL, get_item_field);

        let a = Item {
            id: 1,
            name: "alpha".to_owned(),
            status: "open".to_owned(),
        };
        let b = Item {
            id: 2,
            name: "beta".to_owned(),
            status: "open".to_owned(),
        };

        let orders = [
            vec![
                FeedEvent::Upserted(a.clone()),
                FeedEvent::Upserted(a.clone()),
                FeedEvent::Deleted(2),
            ],
            vec![
                FeedEvent::Deleted(2),
                FeedEvent::Upserted(a.clone()),
                FeedEvent::Upserted(a.clone()),
            ],
            vec![
                FeedEvent::Upserted(a.clone()),
                FeedEvent::Deleted(2),
                FeedEvent::Upserted(a.clone()),
                FeedEvent::Deleted(2),
            ],
        ];

        for events in orders {
            let mut replica = Replica::<Items>::new(|i| i.id);
            replica.store_mut().install_record(2, b.clone());
            reconciler.reconcile_batch(&mut replica, events);

            assert_eq!(replica.store().len(), 1);
            assert_eq!(replica.get(&1).expect("a").expect("ok").as_ref(), &a);
            assert!(replica.get(&2).is_none());
        }
    }

    #[test]
    fn feed_upsert_routes_through_field_aware_invalidation() {
        let reconciler = FeedReconciler::<Items>::with_field_diff(&ItemField::ALL, get_item_field);
        let mut replica = Replica::<Items>::new(|i| i.id);
        let filtered = QueryKey::from_query(&Query::<Items>::new().filter(
            ItemField::Status,
            FilterOp::Eq,
            FilterValue::Text("open".into()),
        ));

        let initial = Item {
            id: 1,
            name: "v1".to_owned(),
            status: "open".to_owned(),
        };
        let t = replica.plan_demand(filtered.clone(), Window::Range { offset: 0, len: 1 });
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

        let gen0 = replica.entry(&filtered).expect("entry").generation();

        // Display-only upsert -> patched in place, no refetch.
        let r1 = reconciler.reconcile(
            &mut replica,
            FeedEvent::Upserted(Item {
                name: "v2".to_owned(),
                ..initial.clone()
            }),
        );
        assert_eq!(r1.refetch.len(), 0);
        assert_eq!(r1.patched_in_place, vec![filtered.clone()]);
        assert_eq!(replica.entry(&filtered).expect("entry").generation(), gen0);

        // Duplicate identical upsert -> NoOp.
        let r_dup = reconciler.reconcile(
            &mut replica,
            FeedEvent::Upserted(Item {
                name: "v2".to_owned(),
                ..initial.clone()
            }),
        );
        assert_eq!(r_dup.refetch.len(), 0);
        assert_eq!(r_dup.patched_in_place.len(), 0);

        // Status change -> filter field touched -> stale + generation bump.
        let r2 = reconciler.reconcile(
            &mut replica,
            FeedEvent::Upserted(Item {
                name: "v2".to_owned(),
                status: "closed".to_owned(),
                ..initial
            }),
        );
        assert_eq!(r2.refetch, vec![filtered.clone()]);
        assert!(replica.entry(&filtered).expect("entry").is_stale());
        assert!(replica.entry(&filtered).expect("entry").generation() > gen0);
    }

    #[test]
    fn feed_reconnect_and_connectivity_recovery_mark_all_stale_and_refetch_observed() {
        let mut replica = Replica::<Items>::new(|i| i.id);
        let observed_key = QueryKey::from_query(&Query::<Items>::new());
        let unobserved_key = QueryKey::from_query(&Query::<Items>::new().search("dormant"));

        for key in [&observed_key, &unobserved_key] {
            let t = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 1 });
            replica
                .complete_fetch(
                    &t[0],
                    Ok(GetListResult {
                        items: vec![Item {
                            id: 1,
                            name: "alpha".to_owned(),
                            status: "open".to_owned(),
                        }],
                        total: Some(1),
                        next: None,
                        drifted: Vec::new(),
                    }),
                )
                .expect("install");
        }

        let mut freshness = FreshnessTracker::<Items>::new(Duration::from_secs(60));
        let _guard = freshness.observe(&observed_key);
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10);
        freshness.record_fetched(&observed_key, now);
        freshness.record_fetched(&unobserved_key, now);

        // Feed reconnect marks ALL entries stale, returns ONLY observed for refetch.
        let to_refetch = mark_stale_on_feed_reconnect(&mut replica, &freshness);
        assert_eq!(to_refetch, vec![observed_key.clone()]);
        assert!(replica.entry(&observed_key).expect("entry").is_stale());
        assert!(replica.entry(&unobserved_key).expect("entry").is_stale());

        // Connectivity recovery reuses the exact same rule.
        let gen_before = replica.entry(&observed_key).expect("entry").generation();
        let to_refetch_again = mark_stale_on_connectivity_recovery(&mut replica, &freshness);
        assert_eq!(to_refetch_again, vec![observed_key.clone()]);
        assert!(replica.entry(&observed_key).expect("entry").generation() > gen_before);
    }
}
