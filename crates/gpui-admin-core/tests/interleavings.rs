//! Adversarial interleaving suite (GA-D007, RSK-01).
//!
//! Deterministic simulated-time tests exercising the RSK-01 named interleavings
//! and asserting the executable invariants of ADR-005 and `resilience.md`:
//! - One-way truth: overlays never mutate canonical `RecordStore` truth.
//! - Subtraction-only rollback: failed/revoked overlays never overwrite truth
//!   with stale `previous` or issue compensating writes.
//! - Generation monotonicity: entry generations never decrease and strictly
//!   increase on every invalidation.
//! - Notification coalescing bounds (RSK-09): at most one observer notification
//!   per frame regardless of how many installs/patches/overlays occur in it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use gpui_admin_core::mutation::{MutationCoordinator, MutationState, Settlement};
use gpui_admin_core::provider::{
    FeedEvent, FieldIdent, FilterOp, FilterValue, GetListResult, MutationError, Query, Resource,
    SortDir, UpdatePatch, Window,
};
use gpui_admin_core::replica::{
    FeedReconciler, FreshnessTracker, Generation, InstallOutcome, QueryKey, ReadDecision, Replica,
    mark_stale_on_feed_reconnect,
};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Order {
    id: u64,
    title: String,
    status: String,
    rank: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum OrderField {
    Id,
    Title,
    Status,
    Rank,
}

impl OrderField {
    const ALL: [Self; 4] = [Self::Id, Self::Title, Self::Status, Self::Rank];
}

impl FieldIdent for OrderField {
    const COUNT: usize = 4;

    fn index(self) -> usize {
        self as usize
    }

    fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Title => "title",
            Self::Status => "status",
            Self::Rank => "rank",
        }
    }
}

struct Orders;

impl Resource for Orders {
    const KEY: &'static str = "orders";
    type Record = Order;
    type Id = u64;
    type Field = OrderField;
    type CreatePayload = String;
}

fn get_order_field(order: &Order, field: OrderField) -> FilterValue {
    match field {
        OrderField::Id => FilterValue::I64(order.id.cast_signed()),
        OrderField::Title => FilterValue::Text(order.title.clone()),
        OrderField::Status => FilterValue::Text(order.status.clone()),
        OrderField::Rank => FilterValue::I64(order.rank),
    }
}

fn wall_time(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
}

fn seed_orders(replica: &mut Replica<Orders>, key: &QueryKey<Orders>, rows: Vec<Order>) {
    let len = rows.len();
    let tickets = replica.plan_demand(key.clone(), Window::Range { offset: 0, len });
    assert_eq!(tickets.len(), 1);
    replica
        .complete_fetch(
            &tickets[0],
            Ok(GetListResult {
                items: rows,
                total: Some(len),
                next: None,
            }),
        )
        .expect("seed fetch");
}

struct DropSentinel(Arc<AtomicBool>);
impl Drop for DropSentinel {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// RSK-01 Case 1a: Failed settlement racing a feed event racing invalidation.
///
/// Asserts one-way truth, subtraction-only rollback (preserving concurrent feed
/// truth beneath a rolled-back overlay), and strict generation monotonicity.
#[test]
fn settlement_failure_racing_feed_event_preserves_feed_truth() {
    let reconciler = FeedReconciler::<Orders>::with_field_diff(&OrderField::ALL, get_order_field);
    let filtered_key = QueryKey::from_query(
        &Query::<Orders>::new()
            .filter(
                OrderField::Status,
                FilterOp::Eq,
                FilterValue::Text("open".into()),
            )
            .sort_by(OrderField::Rank, SortDir::Asc),
    );
    let initial = Order {
        id: 1,
        title: "v0".to_owned(),
        status: "open".to_owned(),
        rank: 1,
    };

    let mut replica = Replica::<Orders>::new(|o| o.id);
    seed_orders(&mut replica, &filtered_key, vec![initial.clone()]);
    let gen0 = replica.entry(&filtered_key).expect("entry").generation();

    let mut coord = MutationCoordinator::<Orders>::new(Duration::from_secs(5));
    let patch = UpdatePatch::<Orders>::new()
        .with(OrderField::Title, FilterValue::Text("local-edit".into()));
    let optimistic = Order {
        title: "local-edit".to_owned(),
        ..initial.clone()
    };
    let mid = coord.stage_update(&mut replica, 1, patch, initial, optimistic);

    // Invariant: one-way truth — staging overlay did NOT touch canonical truth.
    assert_eq!(
        replica
            .get_truth(&1)
            .expect("truth")
            .as_ref()
            .expect("ok")
            .title,
        "v0"
    );
    assert_eq!(
        replica.get(&1).expect("effective").expect("ok").title,
        "local-edit"
    );

    // Window elapses -> transition to InFlight.
    coord.advance(Duration::from_secs(5));
    let batch = coord.begin_due_updates();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].mutation_id, mid);
    assert_eq!(coord.state(mid), Some(MutationState::InFlight));

    // Concurrent feed event lands BEFORE settlement: changes status -> invalidates query!
    let concurrent_truth = Order {
        id: 1,
        title: "server-concurrent".to_owned(),
        status: "closed".to_owned(),
        rank: 1,
    };
    let report = reconciler.reconcile(&mut replica, FeedEvent::Upserted(concurrent_truth));
    assert_eq!(report.refetch, vec![filtered_key.clone()]);
    let gen1 = replica.entry(&filtered_key).expect("entry").generation();
    assert!(gen1 > gen0, "generation must increase on invalidation");

    // In-flight mutation fails with Conflict -> rollback by subtraction!
    let settled = coord
        .settle_update(&mut replica, mid, Err(MutationError::Conflict))
        .expect("settled");
    assert!(matches!(settled, Settlement::Failed { .. }));
    assert_eq!(coord.state(mid), Some(MutationState::RolledBack));
    assert!(!replica.store().has_overlay(&1));

    // Invariant: subtraction-only rollback reveals concurrent_truth, NOT initial `v0`!
    let effective = replica.get(&1).expect("slot").expect("ok");
    assert_eq!(effective.title, "server-concurrent");
    assert_eq!(effective.status, "closed");
    assert!(
        replica.entry(&filtered_key).expect("entry").generation() >= gen1,
        "generation monotonicity"
    );
}

/// RSK-01 Case 1b: Confirmed settlement racing a feed event racing invalidation.
#[test]
fn settlement_confirm_racing_feed_event_keeps_monotonic_generation() {
    let reconciler = FeedReconciler::<Orders>::with_field_diff(&OrderField::ALL, get_order_field);
    let filtered_key = QueryKey::from_query(
        &Query::<Orders>::new()
            .filter(
                OrderField::Status,
                FilterOp::Eq,
                FilterValue::Text("open".into()),
            )
            .sort_by(OrderField::Rank, SortDir::Asc),
    );
    let initial = Order {
        id: 1,
        title: "v0".to_owned(),
        status: "open".to_owned(),
        rank: 1,
    };

    let mut replica = Replica::<Orders>::new(|o| o.id);
    seed_orders(&mut replica, &filtered_key, vec![initial.clone()]);
    let gen0 = replica.entry(&filtered_key).expect("entry").generation();

    let mut coord = MutationCoordinator::<Orders>::new(Duration::from_secs(5));
    let patch = UpdatePatch::<Orders>::new().with(OrderField::Rank, FilterValue::I64(10));
    let optimistic = Order {
        rank: 10,
        ..initial.clone()
    };
    let mid = coord.stage_update(&mut replica, 1, patch, initial.clone(), optimistic);
    coord.advance(Duration::from_secs(5));
    let _ = coord.begin_due_updates();

    // Feed event arrives first.
    let _ = reconciler.reconcile(
        &mut replica,
        FeedEvent::Upserted(Order {
            status: "pending".to_owned(),
            ..initial
        }),
    );
    let gen1 = replica.entry(&filtered_key).expect("entry").generation();
    assert!(gen1 > gen0);

    // Confirmation arrives with canonical server record.
    let canonical = Order {
        id: 1,
        title: "v0".to_owned(),
        status: "pending".to_owned(),
        rank: 10,
    };
    let settled = coord
        .settle_update(&mut replica, mid, Ok(canonical.clone()))
        .expect("settled");
    assert!(matches!(settled, Settlement::Confirmed(_)));
    assert!(!replica.store().has_overlay(&1));
    assert_eq!(
        replica.get(&1).expect("slot").expect("ok").as_ref(),
        &canonical
    );

    // Rank is a sort field -> confirm also invalidates -> gen2 > gen1.
    let gen2 = replica.entry(&filtered_key).expect("entry").generation();
    assert!(gen2 > gen1);
}

/// RSK-01 Case 2: Undo racing window-elapse at exact clock boundaries.
#[test]
fn undo_racing_window_elapse_enforces_exact_dispatch_boundary() {
    let initial = Order {
        id: 1,
        title: "original".to_owned(),
        status: "open".to_owned(),
        rank: 1,
    };

    // 2a: Revoke 1ms before window elapses -> revoked, zero dispatches.
    {
        let mut replica = Replica::<Orders>::new(|o| o.id);
        replica.store_mut().install_record(1, initial.clone());
        let mut coord = MutationCoordinator::<Orders>::new(Duration::from_millis(5_000));
        let patch = UpdatePatch::<Orders>::new()
            .with(OrderField::Title, FilterValue::Text("edited".into()));
        let mid = coord.stage_update(
            &mut replica,
            1,
            patch,
            initial.clone(),
            Order {
                title: "edited".to_owned(),
                ..initial.clone()
            },
        );

        coord.advance(Duration::from_millis(4_999));
        assert!(!coord.is_due(mid));
        assert!(coord.revoke(&mut replica, mid));
        assert_eq!(coord.state(mid), Some(MutationState::Revoked));
        assert_eq!(
            replica.get(&1).expect("slot").expect("ok").title,
            "original"
        );

        coord.advance(Duration::from_millis(10));
        assert!(coord.begin_due_updates().is_empty());
    }

    // 2b: Window elapses AND dispatch begins -> late revoke returns false.
    {
        let mut replica = Replica::<Orders>::new(|o| o.id);
        replica.store_mut().install_record(1, initial.clone());
        let mut coord = MutationCoordinator::<Orders>::new(Duration::from_millis(5_000));
        let patch = UpdatePatch::<Orders>::new()
            .with(OrderField::Title, FilterValue::Text("edited".into()));
        let mid = coord.stage_update(
            &mut replica,
            1,
            patch,
            initial.clone(),
            Order {
                title: "edited".to_owned(),
                ..initial.clone()
            },
        );

        coord.advance(Duration::from_millis(5_000));
        assert!(coord.is_due(mid));
        let dispatched = coord.begin_due_updates();
        assert_eq!(dispatched.len(), 1);
        assert_eq!(coord.state(mid), Some(MutationState::InFlight));

        // Revoke loses the race once in flight.
        assert!(!coord.revoke(&mut replica, mid));
        assert_eq!(coord.state(mid), Some(MutationState::InFlight));
        assert!(replica.store().has_overlay(&1));
    }

    // 2c: Window elapses on the tick, but revoke executes before dispatch poll ->
    // revoke wins cleanly and nothing is ever dispatched.
    {
        let mut replica = Replica::<Orders>::new(|o| o.id);
        replica.store_mut().install_record(1, initial.clone());
        let mut coord = MutationCoordinator::<Orders>::new(Duration::from_millis(5_000));
        let patch = UpdatePatch::<Orders>::new()
            .with(OrderField::Title, FilterValue::Text("edited".into()));
        let mid = coord.stage_update(
            &mut replica,
            1,
            patch,
            initial.clone(),
            Order {
                title: "edited".to_owned(),
                ..initial
            },
        );

        coord.advance(Duration::from_millis(5_000));
        assert!(coord.revoke(&mut replica, mid));
        assert_eq!(coord.state(mid), Some(MutationState::Revoked));
        assert!(coord.begin_due_updates().is_empty());
        assert!(!replica.store().has_overlay(&1));
    }
}

/// RSK-01 Case 3: Stale-generation responses arriving after refetch(es) are
/// discarded, in-flight tasks are cancelled on drop, and generation is strictly
/// monotonic.
#[test]
fn stale_generation_responses_after_refetch_are_discarded() {
    let mut replica = Replica::<Orders>::new(|o| o.id);
    let key = QueryKey::from_query(&Query::<Orders>::new());
    let notifications = Arc::new(AtomicUsize::new(0));
    let n_ref = Arc::clone(&notifications);
    replica.observe_entry(key.clone(), move |_, _| {
        n_ref.fetch_add(1, Ordering::SeqCst);
    });

    // Generation 0 fetch starts + registers cancel-on-drop handle.
    let gen0_tickets = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 1 });
    let gen0 = gen0_tickets[0].generation();
    let gen0_dropped = Arc::new(AtomicBool::new(false));
    assert!(
        replica
            .entry_mut(&key)
            .expect("entry")
            .register_in_flight_task(gen0, DropSentinel(Arc::clone(&gen0_dropped)))
    );

    // Invalidate -> gen1; gen0 task dropped immediately.
    let gen1 = replica.invalidate_entry(&key).expect("gen1");
    assert!(gen1 > gen0);
    assert!(gen0_dropped.load(Ordering::SeqCst));

    let gen1_tickets = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 1 });
    assert_eq!(gen1_tickets[0].generation(), gen1);
    let gen1_dropped = Arc::new(AtomicBool::new(false));
    assert!(
        replica
            .entry_mut(&key)
            .expect("entry")
            .register_in_flight_task(gen1, DropSentinel(Arc::clone(&gen1_dropped)))
    );

    // Second invalidation -> gen2; gen1 task dropped immediately.
    let gen2 = replica.invalidate_entry(&key).expect("gen2");
    assert!(gen2 > gen1);
    assert!(gen1_dropped.load(Ordering::SeqCst));

    let gen2_tickets = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 1 });
    assert_eq!(gen2_tickets[0].generation(), gen2);

    // Gen2 installs fresh data first.
    let fresh = Order {
        id: 1,
        title: "gen2-truth".to_owned(),
        status: "open".to_owned(),
        rank: 1,
    };
    let installed = replica
        .complete_fetch(
            &gen2_tickets[0],
            Ok(GetListResult {
                items: vec![fresh],
                total: Some(1),
                next: None,
            }),
        )
        .expect("gen2 install");
    assert_eq!(installed, 1);
    assert_eq!(notifications.load(Ordering::SeqCst), 1);

    // Late gen1 and gen0 responses arrive out of order -> both discarded!
    for stale_ticket in [&gen1_tickets[0], &gen0_tickets[0]] {
        let count = replica
            .complete_fetch(
                stale_ticket,
                Ok(GetListResult {
                    items: vec![Order {
                        id: 1,
                        title: "zombie".to_owned(),
                        status: "stale".to_owned(),
                        rank: 999,
                    }],
                    total: Some(99),
                    next: None,
                }),
            )
            .expect("stale discard returns Ok(0)");
        assert_eq!(count, 0);
    }

    // Store, entry, total, and observer count are completely untouched by stale responses.
    assert_eq!(notifications.load(Ordering::SeqCst), 1);
    assert_eq!(replica.entry(&key).expect("entry").generation(), gen2);
    assert_eq!(replica.entry(&key).expect("entry").total_u64(), Some(1));
    assert_eq!(
        replica
            .entry(&key)
            .expect("entry")
            .row(0, replica.store())
            .expect("row")
            .expect("ok")
            .title,
        "gen2-truth"
    );

    // Direct entry-level check confirms explicit StaleDiscarded outcome.
    let mut store = gpui_admin_core::replica::RecordStore::<Orders>::new();
    let mut entry = gpui_admin_core::replica::QueryEntry::<Orders>::new(key);
    let _ = entry.invalidate();
    let outcome = entry.install_window_for_generation(
        &mut store,
        Generation::ZERO,
        &Window::Range { offset: 0, len: 1 },
        vec![],
        Some(0),
        None,
    );
    assert_eq!(
        outcome,
        InstallOutcome::StaleDiscarded {
            ticket_generation: Generation::ZERO,
            current_generation: entry.generation(),
        }
    );
}

/// RSK-01 Case 4: Post-confirm stale feed echo lands after confirmation and
/// self-heals on the next event (ADR-005, resilience.md).
#[test]
fn post_confirm_stale_feed_echo_transiently_regresses_and_self_heals() {
    let reconciler = FeedReconciler::<Orders>::with_field_diff(&OrderField::ALL, get_order_field);
    let mut replica = Replica::<Orders>::new(|o| o.id);
    let key = QueryKey::from_query(&Query::<Orders>::new());

    let v1 = Order {
        id: 1,
        title: "v1".to_owned(),
        status: "open".to_owned(),
        rank: 1,
    };
    let v2 = Order {
        id: 1,
        title: "v2-confirmed".to_owned(),
        status: "open".to_owned(),
        rank: 1,
    };
    let v3 = Order {
        id: 1,
        title: "v3-healed".to_owned(),
        status: "open".to_owned(),
        rank: 1,
    };

    seed_orders(&mut replica, &key, vec![v1.clone()]);
    let mut coord = MutationCoordinator::<Orders>::new(Duration::from_secs(2));
    let patch = UpdatePatch::<Orders>::new()
        .with(OrderField::Title, FilterValue::Text("v2-confirmed".into()));
    let mid = coord.stage_update(&mut replica, 1, patch, v1.clone(), v2.clone());
    coord.advance(Duration::from_secs(2));
    let batch = coord.begin_due_updates();
    assert_eq!(batch.len(), 1);
    let settled = coord
        .settle_update(&mut replica, mid, Ok(v2.clone()))
        .expect("confirm");
    assert!(matches!(settled, Settlement::Confirmed(_)));
    assert!(!replica.store().has_overlay(&1));
    assert_eq!(
        replica.get(&1).expect("slot").expect("ok").title,
        "v2-confirmed"
    );

    // Delayed stale feed echo of v1 lands AFTER confirmation (bare LWW).
    let _ = reconciler.reconcile(&mut replica, FeedEvent::Upserted(v1));
    assert_eq!(
        replica.get(&1).expect("slot").expect("ok").title,
        "v1",
        "bare LWW accepts transient stale-echo regression"
    );
    assert!(!replica.store().has_overlay(&1));

    // Next feed event (v3) self-heals truth cleanly.
    let _ = reconciler.reconcile(&mut replica, FeedEvent::Upserted(v3));
    assert_eq!(
        replica.get(&1).expect("slot").expect("ok").title,
        "v3-healed",
        "transient regression self-heals on next event"
    );
}

/// RSK-01 Case 5: Eviction racing observation re-registration.
#[test]
fn eviction_racing_observation_reregistration() {
    let key = QueryKey::from_query(&Query::<Orders>::new());
    let row = Order {
        id: 1,
        title: "warm".to_owned(),
        status: "open".to_owned(),
        rank: 1,
    };

    // Subcase A: Observation re-registration wins before sweep -> NOT evicted.
    {
        let mut replica = Replica::<Orders>::new(|o| o.id);
        seed_orders(&mut replica, &key, vec![row.clone()]);
        let mut freshness = FreshnessTracker::<Orders>::new(Duration::from_secs(30));

        let g1 = freshness.observe(&key);
        freshness.record_fetched(&key, wall_time(100));
        drop(g1);
        assert_eq!(freshness.observer_count(&key), 0);

        // New observer re-registers before sweep fires at t=200 (stale).
        let g2 = freshness.observe(&key);
        assert_eq!(freshness.observer_count(&key), 1);
        let evicted = freshness.sweep(&mut replica, wall_time(200));
        assert_eq!(evicted.len(), 0);
        assert!(replica.entry(&key).is_some());
        assert_eq!(
            freshness.evaluate_read(&replica, &key, wall_time(200)),
            ReadDecision::ServeStaleAndRefetch
        );
        drop(g2);
    }

    // Subcase B: Sweep wins before re-registration -> entry evicted, RecordStore
    // untouched, re-registration cleanly re-creates entry and refetches.
    {
        let mut replica = Replica::<Orders>::new(|o| o.id);
        seed_orders(&mut replica, &key, vec![row.clone()]);
        let mut freshness = FreshnessTracker::<Orders>::new(Duration::from_secs(30));

        let g1 = freshness.observe(&key);
        freshness.record_fetched(&key, wall_time(100));
        drop(g1);

        let evicted = freshness.sweep(&mut replica, wall_time(200));
        assert_eq!(evicted, vec![key.clone()]);
        assert!(replica.entry(&key).is_none());
        // RecordStore is untouched by query-entry eviction.
        assert_eq!(
            replica.get(&1).expect("store intact").expect("ok").title,
            "warm"
        );

        // Re-registration after eviction works cleanly.
        let _g2 = freshness.observe(&key);
        let tickets = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 1 });
        assert_eq!(tickets.len(), 1);
        replica
            .complete_fetch(
                &tickets[0],
                Ok(GetListResult {
                    items: vec![row],
                    total: Some(1),
                    next: None,
                }),
            )
            .expect("refetch after eviction");
        freshness.record_fetched(&key, wall_time(201));
        assert_eq!(
            freshness.evaluate_read(&replica, &key, wall_time(205)),
            ReadDecision::ServeFresh
        );
    }
}

/// Executable invariant (RSK-09): Per-frame notification coalescing bounds
/// notifications to at most 1 per frame across bursts of installs, overlays,
/// feed events, and reconnect invalidations.
#[test]
fn notification_coalescing_bounds_burst_to_one_per_frame() {
    let reconciler = FeedReconciler::<Orders>::with_field_diff(&OrderField::ALL, get_order_field);
    let mut replica = Replica::<Orders>::new(|o| o.id);
    let key = QueryKey::from_query(&Query::<Orders>::new());
    let notifications = Arc::new(AtomicUsize::new(0));
    let n_ref = Arc::clone(&notifications);

    replica.observe_entry(key.clone(), move |_, _| {
        n_ref.fetch_add(1, Ordering::SeqCst);
    });
    replica.set_coalesce_notifications(true);

    // Burst of 10 window installs + overlay stages + feed upserts in ONE frame.
    for i in 0..5u64 {
        let t = replica.plan_demand(
            key.clone(),
            Window::Range {
                offset: usize::try_from(i).expect("offset"),
                len: 1,
            },
        );
        replica
            .complete_fetch(
                &t[0],
                Ok(GetListResult {
                    items: vec![Order {
                        id: i + 1,
                        title: format!("order-{i}"),
                        status: "open".to_owned(),
                        rank: i.cast_signed(),
                    }],
                    total: Some(5),
                    next: None,
                }),
            )
            .expect("install");
    }

    replica.stage_overlay(
        1,
        Order {
            id: 1,
            title: "staged-1".to_owned(),
            status: "open".to_owned(),
            rank: 0,
        },
    );
    let _ = reconciler.reconcile(
        &mut replica,
        FeedEvent::Upserted(Order {
            id: 2,
            title: "feed-2".to_owned(),
            status: "open".to_owned(),
            rank: 1,
        }),
    );

    // Zero notifications fired mid-frame.
    assert_eq!(notifications.load(Ordering::SeqCst), 0);

    // Frame flush fires AT MOST ONCE.
    assert_eq!(replica.flush_frame_notifications(), 1);
    assert_eq!(notifications.load(Ordering::SeqCst), 1);

    // Second flush with no new changes fires ZERO.
    assert_eq!(replica.flush_frame_notifications(), 0);
    assert_eq!(notifications.load(Ordering::SeqCst), 1);

    // Feed reconnect bumps generation monotonically and marks observed for refetch.
    let mut freshness = FreshnessTracker::<Orders>::new(Duration::from_secs(60));
    let _guard = freshness.observe(&key);
    let gen_before = replica.entry(&key).expect("entry").generation();
    let to_refetch = mark_stale_on_feed_reconnect(&mut replica, &freshness);
    assert_eq!(to_refetch, vec![key.clone()]);
    assert!(replica.entry(&key).expect("entry").generation() > gen_before);
}
