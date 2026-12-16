use std::future::Future;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::Thread;

use gpui_admin_core::provider::{
    BulkResult, Capabilities, DataError, DataProvider, DriftedRow, FeedEvent, FeedSink, FieldIdent,
    FieldPermissionMask, FilterValue, GetListParams, GetListResult, MutationError, PaginationMode,
    PermissionHints, Query, Resource, ResourcePermissions, SortDir, UpdatePatch, Window,
};
use gpui_admin_core::replica::{QueryKey, Replica};

use crate::fixture::{WidgetField, Widgets};
use crate::mock::{MockFailure, MockOp, MockProvider, UpdateDialect};
use crate::obligations as ob;
use crate::{
    DriftedRowScript, Outcome, Report, run, run_auth, run_with_feed,
    run_with_feed_and_scripted_drifted_row, run_with_scripted_drifted_row,
};

struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
            return output;
        }
        std::thread::park();
    }
}

fn full(pagination: PaginationMode, counting: bool) -> Capabilities {
    Capabilities {
        pagination,
        counting,
        search: true,
        conditional_update: true,
        change_feed: true,
    }
}

fn assert_all_pass(report: &Report) {
    assert!(report.is_pass(), "conformance failures:\n{report}");
}

#[test]
fn mock_passes_conformance_random_access_with_counting() {
    let caps = full(PaginationMode::RandomAccess, true);
    let report = block_on(run_with_feed_and_scripted_drifted_row(|| {
        MockProvider::conformance(caps)
    }));
    assert_all_pass(&report);
    assert_eq!(report.outcome(ob::WINDOW_RANGE), Some(&Outcome::Passed));
    assert_eq!(
        report.outcome(ob::CAPABILITY_COUNTING),
        Some(&Outcome::Passed)
    );
    assert_eq!(
        report.outcome(ob::CAPABILITY_CHANGE_FEED),
        Some(&Outcome::Passed)
    );
    assert_eq!(report.outcome(ob::QUERY_SORT_NULLS), Some(&Outcome::Passed));
    assert_eq!(
        report.outcome(ob::QUERY_DRIFTED_ROWS),
        Some(&Outcome::Passed)
    );
    assert_eq!(
        report.outcome(ob::QUERY_DRIFTED_ROWS_SCRIPTED),
        Some(&Outcome::Passed)
    );
    assert_eq!(
        report
            .results()
            .iter()
            .filter(|result| result.obligation == ob::QUERY_DRIFTED_ROWS)
            .count(),
        1
    );
    assert_eq!(
        report
            .results()
            .iter()
            .filter(|result| result.obligation == ob::QUERY_DRIFTED_ROWS_SCRIPTED)
            .count(),
        1
    );
}

#[test]
fn mock_passes_conformance_sequential_cursor_without_counting() {
    let caps = full(PaginationMode::SequentialCursor, false);
    let report = block_on(run_with_feed_and_scripted_drifted_row(|| {
        MockProvider::conformance(caps)
    }));
    assert_all_pass(&report);
    assert_eq!(report.outcome(ob::WINDOW_CURSOR), Some(&Outcome::Passed));
    assert_eq!(
        report.outcome(ob::CAPABILITY_COUNTING),
        Some(&Outcome::Passed)
    );

    let mock = MockProvider::conformance(caps);
    block_on(mock.create::<Widgets>(&("solo".into(), 1, None))).expect("create");
    let page = block_on(mock.get_list::<Widgets>(GetListParams {
        query: Query::new(),
        window: Window::Cursor {
            after: None,
            len: 10,
        },
    }))
    .expect("page");
    assert_eq!(page.total, None, "totals are reported as absent");
}

#[test]
fn mock_passes_conformance_in_every_toggle_combination() {
    for pagination in [
        PaginationMode::RandomAccess,
        PaginationMode::SequentialCursor,
    ] {
        for bits in 0..16u8 {
            let caps = Capabilities {
                pagination,
                counting: bits & 1 != 0,
                search: bits & 2 != 0,
                conditional_update: bits & 4 != 0,
                change_feed: bits & 8 != 0,
            };
            for dialect in [UpdateDialect::Patch, UpdateDialect::Put] {
                for preconditions in [false, true] {
                    let report = block_on(run_with_feed(|| {
                        MockProvider::conformance(caps)
                            .with_dialect(dialect)
                            .with_bulk_preconditions(preconditions)
                            .with_latency(2)
                    }));
                    assert!(
                        report.is_pass(),
                        "{caps:?} {dialect:?} preconditions={preconditions}:\n{report}"
                    );
                }
            }
        }
    }
}

#[test]
fn mock_auth_passes_auth_obligations() {
    let report = block_on(run_auth(
        &MockProvider::conformance(Capabilities::minimal()),
    ));
    assert_all_pass(&report);
    assert_eq!(report.results().len(), 2);
}

#[derive(Clone, Copy, Debug)]
enum Fault {
    ShiftedWindow,
    DishonestCounting,
    IgnoredSearch,
    IgnoredPreconditions,
    ReversedNullSort,
    InventedDriftedRow,
    InventedDriftedRowInDecodableWindow,
    DroppedScriptedDriftedRow,
    MispositionedScriptedDriftedRow,
}

/// A deliberately broken provider: the mock with one injected contract violation.
struct Broken {
    inner: MockProvider,
    declared: Capabilities,
    fault: Fault,
}

impl Broken {
    fn new(fault: Fault) -> Self {
        let declared = full(PaginationMode::RandomAccess, true);
        let actual = match fault {
            Fault::ShiftedWindow
            | Fault::ReversedNullSort
            | Fault::InventedDriftedRow
            | Fault::InventedDriftedRowInDecodableWindow
            | Fault::DroppedScriptedDriftedRow
            | Fault::MispositionedScriptedDriftedRow => declared,
            Fault::DishonestCounting => Capabilities {
                counting: false,
                ..declared
            },
            Fault::IgnoredSearch => Capabilities {
                search: true,
                ..declared
            },
            Fault::IgnoredPreconditions => Capabilities {
                conditional_update: false,
                ..declared
            },
        };
        Self {
            inner: MockProvider::conformance(actual),
            declared,
            fault,
        }
    }
}

impl DriftedRowScript for Broken {
    fn script_undecodable_widget_row(
        &self,
        position: usize,
        id: Option<u64>,
        field: Option<WidgetField>,
        message: &str,
    ) {
        self.inner
            .script_undecodable_widget_row(position, id, field, message);
    }
}

impl DataProvider for Broken {
    fn capabilities(&self) -> Capabilities {
        self.declared
    }

    fn get_list<R: Resource>(
        &self,
        mut params: GetListParams<R>,
    ) -> impl Future<Output = Result<GetListResult<R>, DataError>> + Send {
        let reverse_note_sort = matches!(self.fault, Fault::ReversedNullSort)
            && params
                .query
                .sort
                .iter()
                .any(|(field, _)| field.name() == "note");
        let invent_drifted_row = matches!(self.fault, Fault::InventedDriftedRow);
        let invent_in_decodable_window =
            matches!(self.fault, Fault::InventedDriftedRowInDecodableWindow);
        let drop_drifted_rows = matches!(self.fault, Fault::DroppedScriptedDriftedRow);
        let misposition_drifted_rows = matches!(self.fault, Fault::MispositionedScriptedDriftedRow);
        match self.fault {
            Fault::ShiftedWindow => {
                if let Window::Range { offset, .. } = &mut params.window {
                    *offset += 1;
                }
            }
            Fault::IgnoredSearch => params.query.search = None,
            Fault::DishonestCounting
            | Fault::IgnoredPreconditions
            | Fault::ReversedNullSort
            | Fault::InventedDriftedRow
            | Fault::InventedDriftedRowInDecodableWindow
            | Fault::DroppedScriptedDriftedRow
            | Fault::MispositionedScriptedDriftedRow => {}
        }
        let page = self.inner.get_list(params);
        async move {
            let mut result = page.await;
            if let Ok(page) = &mut result {
                if reverse_note_sort {
                    page.items.reverse();
                }
                if invent_drifted_row || (invent_in_decodable_window && page.drifted.is_empty()) {
                    page.drifted.push(DriftedRow {
                        position: 0,
                        id: None,
                        field: None,
                        message: "invented drift".to_owned(),
                    });
                }
                if drop_drifted_rows {
                    page.drifted.clear();
                }
                if misposition_drifted_rows {
                    for row in &mut page.drifted {
                        row.position = row.position.saturating_add(1);
                    }
                }
            }
            result
        }
    }

    fn get_one<R: Resource>(
        &self,
        id: R::Id,
    ) -> impl Future<Output = Result<R::Record, DataError>> + Send {
        self.inner.get_one::<R>(id)
    }

    fn get_many<R: Resource>(
        &self,
        ids: &[R::Id],
    ) -> impl Future<Output = Result<Vec<R::Record>, DataError>> + Send {
        self.inner.get_many::<R>(ids)
    }

    fn create<R: Resource>(
        &self,
        payload: &R::CreatePayload,
    ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send {
        self.inner.create::<R>(payload)
    }

    fn update<R: Resource>(
        &self,
        id: R::Id,
        patch: &UpdatePatch<R>,
        previous: &R::Record,
    ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send {
        self.inner.update(id, patch, previous)
    }

    fn delete<R: Resource>(
        &self,
        id: R::Id,
        previous: &R::Record,
    ) -> impl Future<Output = Result<(), MutationError<R>>> + Send {
        self.inner.delete::<R>(id, previous)
    }

    fn create_many<R: Resource>(
        &self,
        payloads: &[R::CreatePayload],
    ) -> impl Future<Output = Result<BulkResult<R, R::Record>, MutationError<R>>> + Send {
        self.inner.create_many::<R>(payloads)
    }

    fn update_many<R: Resource>(
        &self,
        ids: &[R::Id],
        patch: &UpdatePatch<R>,
    ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send {
        self.inner.update_many(ids, patch)
    }

    fn delete_many<R: Resource>(
        &self,
        ids: &[R::Id],
    ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send {
        self.inner.delete_many::<R>(ids)
    }
}

fn failure(report: &Report, obligation: &str) -> (String, String) {
    match report.outcome(obligation) {
        Some(Outcome::Failed { observed, required }) => (observed.clone(), required.clone()),
        other => panic!("expected {obligation} to fail, got {other:?}\n{report}"),
    }
}

#[test]
fn wrong_window_offsets_fail_the_windowing_obligation_with_rows() {
    let report = block_on(run(|| Broken::new(Fault::ShiftedWindow)));
    let (observed, required) = failure(&report, ob::WINDOW_RANGE);
    assert_eq!(
        observed,
        r#"Range { offset: 0, len: 3 } rows: [(6, "zeta", 2, None), (2, "beta", 3, None), (1, "alpha one", 5, Some("first"))]"#
    );
    assert_eq!(
        required,
        r#"Range { offset: 0, len: 3 } rows: [(4, "delta", 1, None), (6, "zeta", 2, None), (2, "beta", 3, None)]"#
    );
    assert!(report.to_string().contains("FAIL window.range: observed"));
}

#[test]
fn dishonest_counting_declaration_is_identified() {
    let report = block_on(run(|| Broken::new(Fault::DishonestCounting)));
    let (observed, required) = failure(&report, ob::CAPABILITY_COUNTING);
    assert_eq!(observed, "total (counting declared): None");
    assert_eq!(required, "total (counting declared): Some(7)");
    assert_eq!(report.failures().count(), 1, "{report}");
}

#[test]
fn dishonest_search_declaration_is_identified() {
    let report = block_on(run(|| Broken::new(Fault::IgnoredSearch)));
    let (observed, _) = failure(&report, ob::CAPABILITY_SEARCH);
    assert!(
        observed.starts_with("search \"alpha\" (search declared)"),
        "{observed}"
    );
    assert_eq!(report.failures().count(), 1, "{report}");
}

#[test]
fn dishonest_conditional_update_declaration_is_identified() {
    let report = block_on(run(|| Broken::new(Fault::IgnoredPreconditions)));
    let (_, required) = failure(&report, ob::CAPABILITY_CONDITIONAL_UPDATE);
    assert!(
        required.contains("conditional_update declared"),
        "{required}"
    );
    assert_eq!(report.failures().count(), 1, "{report}");
}

#[test]
fn reversed_null_order_fails_the_null_sorting_obligation() {
    let report = block_on(run(|| Broken::new(Fault::ReversedNullSort)));
    let (observed, required) = failure(&report, ob::QUERY_SORT_NULLS);
    assert_eq!(
        observed,
        "sort note Asc null placement: [true, true, true, false, false, false, false]"
    );
    assert_eq!(
        required,
        "sort note Asc null placement: [false, false, false, false, true, true, true]"
    );
    assert_eq!(report.failures().count(), 1, "{report}");
}

#[test]
fn invented_drifted_rows_fail_the_drifted_row_obligation() {
    let report = block_on(run(|| Broken::new(Fault::InventedDriftedRow)));
    let (observed, required) = failure(&report, ob::QUERY_DRIFTED_ROWS);
    assert_eq!(observed, "drifted rows in a decodable window: false");
    assert_eq!(required, "drifted rows in a decodable window: true");
    assert_eq!(report.failures().count(), 1, "{report}");
}

#[test]
fn spurious_drift_in_decodable_window_fails_despite_passing_scripted_window() {
    let report = block_on(run_with_scripted_drifted_row(|| {
        Broken::new(Fault::InventedDriftedRowInDecodableWindow)
    }));
    assert!(!report.is_pass(), "{report}");
    let (observed, required) = failure(&report, ob::QUERY_DRIFTED_ROWS);
    assert_eq!(observed, "drifted rows in a decodable window: false");
    assert_eq!(required, "drifted rows in a decodable window: true");
    assert_eq!(
        report.outcome(ob::QUERY_DRIFTED_ROWS_SCRIPTED),
        Some(&Outcome::Passed),
        "{report}"
    );
}

#[test]
fn dropped_scripted_drifted_row_fails_the_exact_obligation() {
    let report = block_on(run_with_scripted_drifted_row(|| {
        Broken::new(Fault::DroppedScriptedDriftedRow)
    }));
    let (observed, required) = failure(&report, ob::QUERY_DRIFTED_ROWS_SCRIPTED);
    assert_eq!(observed, "drifted row metadata: []");
    assert_eq!(
        required,
        r#"drifted row metadata: [DriftedRow { position: 1, id: Some(2), field: Some("note"), message: "scripted undecodable row" }]"#
    );
    assert_eq!(report.failures().count(), 1, "{report}");
}

#[test]
fn mispositioned_scripted_drifted_row_fails_the_exact_obligation() {
    let report = block_on(run_with_scripted_drifted_row(|| {
        Broken::new(Fault::MispositionedScriptedDriftedRow)
    }));
    let (observed, required) = failure(&report, ob::QUERY_DRIFTED_ROWS_SCRIPTED);
    assert_eq!(
        observed,
        r#"drifted row metadata: [DriftedRow { position: 2, id: Some(2), field: Some("note"), message: "scripted undecodable row" }]"#
    );
    assert_eq!(
        required,
        r#"drifted row metadata: [DriftedRow { position: 1, id: Some(2), field: Some("note"), message: "scripted undecodable row" }]"#
    );
    assert_eq!(report.failures().count(), 1, "{report}");
}

#[test]
fn bulk_update_loops_singular_updates_and_reports_partial_failure() {
    let mock = MockProvider::conformance(Capabilities::minimal());
    let a = block_on(mock.create::<Widgets>(&("a".into(), 1, None))).expect("a");
    let b = block_on(mock.create::<Widgets>(&("b".into(), 2, None))).expect("b");
    let patch =
        UpdatePatch::<Widgets>::new().with(WidgetField::Name, FilterValue::Text(String::new()));
    let result =
        block_on(mock.update_many::<Widgets>(&[a.0, 99, b.0], &patch)).expect("dispatched");
    assert_eq!(result.ok.len(), 0);
    let errors: Vec<(usize, String)> = result
        .errors
        .iter()
        .map(|(i, e)| (*i, format!("{e:?}")))
        .collect();
    assert_eq!(
        errors,
        vec![
            (0, r#"Validation([(Name, "must not be empty")])"#.to_owned()),
            (1, "Data(NotFound)".to_owned()),
            (2, r#"Validation([(Name, "must not be empty")])"#.to_owned()),
        ]
    );
    let singular: Vec<(MockOp, Option<String>)> = mock
        .calls()
        .into_iter()
        .filter(|c| c.op == MockOp::Update)
        .map(|c| (c.op, c.id))
        .collect();
    assert_eq!(
        singular,
        vec![
            (MockOp::Update, Some("1".into())),
            (MockOp::Update, Some("99".into())),
            (MockOp::Update, Some("2".into())),
        ]
    );
}

#[test]
fn bulk_with_required_preconditions_fails_fast_before_any_write() {
    let caps = Capabilities {
        conditional_update: true,
        ..Capabilities::minimal()
    };
    let mock = MockProvider::conformance(caps).with_bulk_preconditions(true);
    let a = block_on(mock.create::<Widgets>(&("a".into(), 1, None))).expect("a");
    let patch = UpdatePatch::<Widgets>::new().with(WidgetField::Rank, FilterValue::I64(9));
    let err = block_on(mock.update_many::<Widgets>(&[a.0], &patch)).expect_err("fail fast");
    assert!(matches!(
        err,
        MutationError::Data(DataError::UnsupportedQuery { .. })
    ));
    assert_eq!(mock.records::<Widgets>(), vec![a]);
    assert!(!mock.calls().iter().any(|c| c.op == MockOp::Update));
}

#[test]
fn scripted_failures_and_latency_are_deterministic() {
    let mock = MockProvider::conformance(Capabilities::minimal()).with_latency(3);
    mock.script_failure(MockOp::GetOne, MockFailure::Transport { retryable: true });
    mock.script_failure(MockOp::Update, MockFailure::Conflict);

    let mut polls = 0;
    let mut future = pin!(mock.get_one::<Widgets>(1));
    let mut cx = Context::from_waker(Waker::noop());
    let first = loop {
        polls += 1;
        if let Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            break out;
        }
    };
    assert_eq!(polls, 4);
    assert!(matches!(
        first,
        Err(DataError::Transport {
            retryable: true,
            ..
        })
    ));
    assert!(matches!(
        block_on(mock.get_one::<Widgets>(1)),
        Err(DataError::NotFound)
    ));

    let a = block_on(mock.create::<Widgets>(&("a".into(), 1, None))).expect("a");
    let patch = UpdatePatch::<Widgets>::new();
    assert!(matches!(
        block_on(mock.update::<Widgets>(a.0, &patch, &a)),
        Err(MutationError::Conflict)
    ));
    assert!(block_on(mock.update::<Widgets>(a.0, &patch, &a)).is_ok());
}

#[test]
fn scripted_undecodable_row_is_window_positioned_and_one_shot() {
    let mock = MockProvider::conformance(Capabilities {
        pagination: PaginationMode::RandomAccess,
        ..Capabilities::minimal()
    });
    for row in [
        (1, "one".to_owned(), 1, Some("n1".to_owned())),
        (2, "two".to_owned(), 2, Some("n2".to_owned())),
        (3, "three".to_owned(), 3, Some("n3".to_owned())),
        (4, "four".to_owned(), 4, Some("n4".to_owned())),
    ] {
        mock.insert::<Widgets>(row).expect("insert");
    }
    mock.script_undecodable_row::<Widgets>(
        2,
        Some(3),
        Some(WidgetField::Note),
        "note payload is not UTF-8",
    );

    let params = || GetListParams::<Widgets> {
        query: Query::new().sort_by(WidgetField::Rank, SortDir::Asc),
        window: Window::Range { offset: 1, len: 3 },
    };
    let page = block_on(mock.get_list(params())).expect("scripted page");
    let item_ids: Vec<u64> = page.items.iter().map(|row| row.0).collect();
    assert_eq!(item_ids, vec![2, 4]);
    assert_eq!(page.drifted.len(), 1);
    let drifted = &page.drifted[0];
    assert_eq!(drifted.position, 1);
    assert_eq!(drifted.id, Some(3));
    assert_eq!(drifted.field, Some("note"));
    assert_eq!(drifted.message, "note payload is not UTF-8");

    let next = block_on(mock.get_list(params())).expect("unscripted page");
    let item_ids: Vec<u64> = next.items.iter().map(|row| row.0).collect();
    assert_eq!(item_ids, vec![2, 3, 4]);
    assert_eq!(next.drifted, Vec::new());
}

fn fetch_into_replica(
    replica: &mut Replica<Widgets>,
    mock: &MockProvider,
    key: &QueryKey<Widgets>,
    offset: usize,
    len: usize,
) -> usize {
    let ticket = replica
        .plan_demand(key.clone(), Window::Range { offset, len })
        .remove(0);
    let result = block_on(mock.get_list::<Widgets>(ticket.params()));
    replica.complete_fetch(&ticket, result).expect("install")
}

fn ranked_key() -> QueryKey<Widgets> {
    QueryKey::from_query(&Query::<Widgets>::new().sort_by(WidgetField::Rank, SortDir::Asc))
}

#[test]
fn replica_contains_identified_drifted_row_and_preserves_siblings() {
    let mock = MockProvider::conformance(Capabilities {
        pagination: PaginationMode::RandomAccess,
        ..Capabilities::minimal()
    });
    for row in [
        (1, "one".to_owned(), 1, Some("n1".to_owned())),
        (2, "two".to_owned(), 2, Some("n2".to_owned())),
        (3, "three".to_owned(), 3, Some("n3".to_owned())),
    ] {
        mock.insert::<Widgets>(row).expect("insert");
    }
    mock.script_undecodable_row::<Widgets>(
        1,
        Some(2),
        Some(WidgetField::Note),
        "note payload is malformed",
    );

    let mut replica = Replica::<Widgets>::new(|row| row.0);
    let key = ranked_key();
    assert_eq!(fetch_into_replica(&mut replica, &mock, &key, 0, 3), 3);

    let entry = replica.entry(&key).expect("entry");
    assert!(entry.is_row_loaded(1));
    assert_eq!(entry.row_id(1), Some(&2));
    let first = entry
        .row(0, replica.store())
        .and_then(Result::ok)
        .expect("first sibling");
    assert_eq!(first.0, 1);
    let drift = entry
        .row(1, replica.store())
        .and_then(Result::err)
        .expect("drift");
    assert_eq!(drift.field(), Some("note"));
    assert_eq!(drift.message(), "note payload is malformed");
    let third = entry
        .row(2, replica.store())
        .and_then(Result::ok)
        .expect("second sibling");
    assert_eq!(third.0, 3);
    assert!(matches!(
        replica.get_truth(&2),
        Some(Err(err)) if err.message() == "note payload is malformed"
    ));

    let view = replica.memoized_view(&key).expect("view");
    let indices: Vec<usize> = view.iter().map(|(index, _)| index).collect();
    assert_eq!(indices, vec![0, 1, 2]);
    assert!(matches!(
        view.get(1),
        Some(Err(err)) if err.field() == Some("note")
    ));
}

#[test]
fn replica_retains_unidentified_drifted_row_at_its_exact_position() {
    let mock = MockProvider::conformance(Capabilities {
        pagination: PaginationMode::RandomAccess,
        ..Capabilities::minimal()
    });
    for row in [
        (1, "one".to_owned(), 1, None),
        (2, "two".to_owned(), 2, None),
        (3, "three".to_owned(), 3, None),
        (4, "four".to_owned(), 4, None),
        (5, "five".to_owned(), 5, None),
    ] {
        mock.insert::<Widgets>(row).expect("insert");
    }
    mock.script_undecodable_row::<Widgets>(3, None, None, "row header is malformed");

    let mut replica = Replica::<Widgets>::new(|row| row.0);
    let key = ranked_key();
    assert_eq!(fetch_into_replica(&mut replica, &mock, &key, 2, 3), 3);

    let entry = replica.entry(&key).expect("entry");
    assert!(entry.is_row_loaded(3));
    assert_eq!(entry.row_id(3), None);
    let left = entry
        .row(2, replica.store())
        .and_then(Result::ok)
        .expect("left sibling");
    assert_eq!(left.0, 3);
    let drift = entry
        .row(3, replica.store())
        .and_then(Result::err)
        .expect("positional drift");
    assert_eq!(drift.field(), None);
    assert_eq!(drift.message(), "row header is malformed");
    let right = entry
        .row(4, replica.store())
        .and_then(Result::ok)
        .expect("right sibling");
    assert_eq!(right.0, 5);
    assert_eq!(replica.store().len(), 2);

    let view = replica.memoized_view(&key).expect("view");
    let indices: Vec<usize> = view.iter().map(|(index, _)| index).collect();
    assert_eq!(indices, vec![2, 3, 4]);
    assert!(matches!(
        view.get(3),
        Some(Err(err)) if err.message() == "row header is malformed"
    ));
}

#[test]
fn feed_events_are_injectable_and_unsubscribe_on_drop() {
    use gpui_admin_core::provider::SyncProvider;

    let mock = MockProvider::conformance(full(PaginationMode::RandomAccess, true));
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink_seen = Arc::clone(&seen);
    let subscription = block_on(mock.subscribe(FeedSink::<Widgets>::new(move |event| {
        let tag = match event {
            FeedEvent::Upserted(row) => format!("up {}", row.0),
            FeedEvent::Deleted(id) => format!("del {id}"),
        };
        sink_seen.lock().expect("lock").push(tag);
    })))
    .expect("subscribe");
    mock.emit::<Widgets>(&FeedEvent::Deleted(41));
    let row = block_on(mock.create::<Widgets>(&("a".into(), 1, None))).expect("a");
    block_on(mock.delete::<Widgets>(row.0, &row)).expect("delete");
    drop(subscription);
    mock.emit::<Widgets>(&FeedEvent::Deleted(42));
    assert_eq!(*seen.lock().expect("lock"), vec!["del 41", "up 1", "del 1"]);

    let quiet = MockProvider::conformance(Capabilities::minimal());
    assert!(matches!(
        block_on(quiet.subscribe(FeedSink::<Widgets>::new(|_| {}))),
        Err(DataError::UnsupportedQuery { .. })
    ));
}

#[test]
fn permission_hints_shapes_are_configurable() {
    use gpui_admin_core::provider::AuthProvider;

    let mut fields = FieldPermissionMask::allow_all();
    fields.set_write(WidgetField::Rank, false);
    let hints = PermissionHints::new().with(
        Widgets::KEY,
        ResourcePermissions {
            delete: false,
            fields,
            ..ResourcePermissions::allow_all()
        },
    );
    let mock =
        MockProvider::conformance(Capabilities::minimal()).with_permission_hints(hints.clone());
    let got = block_on(mock.permission_hints()).expect("hints");
    assert_eq!(got, hints);
    let widgets = got.get(Widgets::KEY).expect("hinted");
    assert!(!widgets.delete);
    assert!(!widgets.fields.can_write(WidgetField::Rank));
    assert!(widgets.fields.can_write(WidgetField::Name));
}

#[test]
fn unsupported_window_shape_is_rejected_loudly() {
    let mock = MockProvider::conformance(Capabilities::minimal());
    let result = block_on(mock.get_list::<Widgets>(GetListParams {
        query: Query::new(),
        window: Window::Range { offset: 0, len: 1 },
    }));
    assert!(matches!(result, Err(DataError::UnsupportedQuery { .. })));
}

#[test]
fn null_operands_match_no_comparison() {
    use gpui_admin_core::provider::FilterOp;

    let mock = MockProvider::conformance(Capabilities {
        pagination: PaginationMode::RandomAccess,
        ..Capabilities::minimal()
    });
    block_on(mock.create::<Widgets>(&("noted".into(), 1, Some("n".into())))).expect("noted");
    block_on(mock.create::<Widgets>(&("bare".into(), 2, None))).expect("bare");
    let names = |op, value| {
        let page = block_on(mock.get_list::<Widgets>(GetListParams {
            query: Query::new().filter(WidgetField::Note, op, value),
            window: Window::Range { offset: 0, len: 10 },
        }))
        .expect("page");
        page.items.into_iter().map(|r| r.1).collect::<Vec<_>>()
    };
    assert_eq!(
        names(FilterOp::Neq, FilterValue::Text("x".into())),
        vec!["noted"]
    );
    assert_eq!(
        names(FilterOp::Lt, FilterValue::Text("z".into())),
        vec!["noted"]
    );
    assert_eq!(names(FilterOp::Eq, FilterValue::Null), Vec::<String>::new());
    assert_eq!(names(FilterOp::IsNull, FilterValue::Null), vec!["bare"]);
}

#[test]
fn created_ids_skip_inserted_records() {
    let mock = MockProvider::conformance(Capabilities::minimal());
    mock.insert::<Widgets>((1, "fixture".into(), 0, None))
        .expect("insert");
    mock.insert::<Widgets>((1, "replaced".into(), 0, None))
        .expect("replace");
    let created = block_on(mock.create::<Widgets>(&("new".into(), 1, None))).expect("create");
    assert_eq!(created.0, 2);
    assert_eq!(
        block_on(mock.get_one::<Widgets>(1)).expect("fixture").1,
        "replaced"
    );
    assert_eq!(mock.records::<Widgets>().len(), 2);
}
