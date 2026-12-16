//! The runnable obligation checklist and its failure report.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Arc, Mutex};

use gpui_admin_core::provider::{
    AuthProvider, Capabilities, DataError, DataProvider, DriftedRow, FeedEvent, FeedSink, FilterOp,
    FilterValue, GetListParams, MutationError, PaginationMode, Query, SortDir, SyncProvider,
    UpdatePatch, Window,
};

use crate::fixture::{self, NewWidget, WidgetField, WidgetRecord, Widgets};

/// Deterministic test-double injection used by the exact drifted-row form of
/// the drifted-row obligation.
///
/// The normal [`run`] cannot manufacture an undecodable [`Widgets`] row through
/// the typed Provider contract, so Providers with no drift satisfy the
/// obligation by returning an empty `drifted` list. A test double implementing
/// this trait can additionally be driven by
/// [`run_with_scripted_drifted_row`], which scripts one undecodable row and
/// checks its siblings, position, identity, field attribution, and message.
pub trait DriftedRowScript {
    /// Makes the next `get_list` of [`Widgets`] treat the row at `position` in
    /// the filtered, searched, and sorted result (before pagination) as
    /// undecodable, while preserving the decodable identity, field attribution,
    /// and message supplied here.
    fn script_undecodable_widget_row(
        &self,
        position: usize,
        id: Option<u64>,
        field: Option<WidgetField>,
        message: &str,
    );
}

/// Stable obligation identifiers.
pub mod obligations {
    /// `capabilities()` is a static declaration.
    pub const CAPABILITIES_STABLE: &str = "capabilities.stable";
    /// `create` stores and returns the payload's Fields.
    pub const SEED_CREATE: &str = "mutation.create";
    /// `get_one` returns the stored Record.
    pub const READ_GET_ONE: &str = "read.get_one";
    /// `get_one` of an absent id is `DataError::NotFound`.
    pub const READ_GET_ONE_MISSING: &str = "error.not_found";
    /// `get_many` returns exactly the present ids.
    pub const READ_GET_MANY: &str = "read.get_many";
    /// Typed filters are AND-composed and exact.
    pub const QUERY_FILTER: &str = "query.filter";
    /// Sort keys order the result.
    pub const QUERY_SORT: &str = "query.sort";
    /// Nulls sort largest: last under `Asc` and first under `Desc`.
    pub const QUERY_SORT_NULLS: &str = "query.sort.nulls";
    /// Rows a Provider cannot decode are contained in `drifted`; a window of
    /// decodable rows carries an empty `drifted` list.
    pub const QUERY_DRIFTED_ROWS: &str = "query.drifted_rows";
    /// The scripted exact form of the drifted-row obligation: one undecodable
    /// row appears in one window and every decodable sibling must remain in
    /// `items`. Exercised only by [`crate::run_with_scripted_drifted_row`] and
    /// reported separately from [`QUERY_DRIFTED_ROWS`] so decodable-window
    /// honesty and scripted undecodable-row containment cannot overwrite each
    /// other.
    pub const QUERY_DRIFTED_ROWS_SCRIPTED: &str = "query.drifted_rows.scripted";
    /// `Window::Range` returns exactly the requested rows (RandomAccess).
    pub const WINDOW_RANGE: &str = "window.range";
    /// Walking `Window::Cursor` yields every row once, in order (SequentialCursor).
    pub const WINDOW_CURSOR: &str = "window.cursor";
    /// `total` is present iff `counting` is declared, and exact.
    pub const CAPABILITY_COUNTING: &str = "capability.counting";
    /// Search matches iff declared; otherwise it is rejected loudly.
    pub const CAPABILITY_SEARCH: &str = "capability.search";
    /// A sparse patch changes only its dirty Fields (either dialect).
    pub const MUTATION_UPDATE_SPARSE: &str = "mutation.update_sparse";
    /// Updating an absent id is `MutationError::Data(NotFound)`.
    pub const MUTATION_UPDATE_MISSING: &str = "mutation.update_missing";
    /// A stale `previous` (update or delete) conflicts iff `conditional_update` is declared.
    pub const CAPABILITY_CONDITIONAL_UPDATE: &str = "capability.conditional_update";
    /// `delete` removes the Record; deleting again is `NotFound`.
    pub const MUTATION_DELETE: &str = "mutation.delete";
    /// `create_many` reports one outcome per item, in request order.
    pub const BULK_CREATE_MANY: &str = "bulk.create_many";
    /// `update_many` reports partial failure per item, or (only when
    /// `conditional_update` is declared) fails fast untouched.
    pub const BULK_UPDATE_MANY: &str = "bulk.update_many";
    /// `delete_many` reports partial failure per item, or (only when
    /// `conditional_update` is declared) fails fast untouched.
    pub const BULK_DELETE_MANY: &str = "bulk.delete_many";
    /// A declared change feed delivers committed mutations.
    pub const CAPABILITY_CHANGE_FEED: &str = "capability.change_feed";
    /// `AuthProvider::check_session` resolves an Identity.
    pub const AUTH_CHECK_SESSION: &str = "auth.check_session";
    /// `AuthProvider::permission_hints` resolves the advisory vocabulary.
    pub const AUTH_PERMISSION_HINTS: &str = "auth.permission_hints";
}

use obligations as ob;

/// Result of one obligation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The obligation holds.
    Passed,
    /// The obligation is violated.
    Failed {
        /// What the Provider did.
        observed: String,
        /// What the contract requires.
        required: String,
    },
    /// The obligation was not exercised.
    Skipped {
        /// Why.
        reason: String,
    },
}

/// One obligation and its outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObligationResult {
    /// Stable identifier from [`obligations`].
    pub obligation: &'static str,
    /// The outcome.
    pub outcome: Outcome,
}

/// Every obligation's outcome, in execution order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    results: Vec<ObligationResult>,
}

impl Report {
    /// Every result.
    #[must_use]
    pub fn results(&self) -> &[ObligationResult] {
        &self.results
    }

    /// The failed results.
    pub fn failures(&self) -> impl Iterator<Item = &ObligationResult> {
        self.results
            .iter()
            .filter(|r| matches!(r.outcome, Outcome::Failed { .. }))
    }

    /// Whether no obligation failed.
    #[must_use]
    pub fn is_pass(&self) -> bool {
        self.failures().next().is_none()
    }

    /// The outcome of `obligation`, if it ran.
    #[must_use]
    pub fn outcome(&self, obligation: &str) -> Option<&Outcome> {
        self.results
            .iter()
            .find(|r| r.obligation == obligation)
            .map(|r| &r.outcome)
    }

    /// Merges `other`'s results after this report's.
    pub fn extend(&mut self, other: Report) {
        self.results.extend(other.results);
    }

    fn pass(&mut self, obligation: &'static str) {
        self.push(obligation, Outcome::Passed);
    }

    fn fail(
        &mut self,
        obligation: &'static str,
        observed: impl Into<String>,
        required: impl Into<String>,
    ) {
        self.push(
            obligation,
            Outcome::Failed {
                observed: observed.into(),
                required: required.into(),
            },
        );
    }

    fn skip(&mut self, obligation: &'static str, reason: impl Into<String>) {
        self.push(
            obligation,
            Outcome::Skipped {
                reason: reason.into(),
            },
        );
    }

    fn record(&mut self, obligation: &'static str, check: Result<(), Violation>) {
        match check {
            Ok(()) => self.pass(obligation),
            Err(v) => self.fail(obligation, v.observed, v.required),
        }
    }

    fn push(&mut self, obligation: &'static str, outcome: Outcome) {
        self.results.push(ObligationResult {
            obligation,
            outcome,
        });
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for r in &self.results {
            match &r.outcome {
                Outcome::Passed => writeln!(f, "PASS {}", r.obligation)?,
                Outcome::Failed { observed, required } => {
                    writeln!(
                        f,
                        "FAIL {}: observed {observed}; required {required}",
                        r.obligation
                    )?;
                }
                Outcome::Skipped { reason } => writeln!(f, "SKIP {}: {reason}", r.obligation)?,
            }
        }
        Ok(())
    }
}

struct Violation {
    observed: String,
    required: String,
}

fn violation(observed: impl fmt::Debug, required: impl fmt::Debug) -> Violation {
    Violation {
        observed: format!("{observed:?}"),
        required: format!("{required:?}"),
    }
}

#[allow(clippy::needless_pass_by_value)]
fn ensure<T: PartialEq + fmt::Debug>(
    context: &str,
    observed: T,
    required: T,
) -> Result<(), Violation> {
    if observed == required {
        Ok(())
    } else {
        Err(Violation {
            observed: format!("{context}: {observed:?}"),
            required: format!("{context}: {required:?}"),
        })
    }
}

/// Runs every `DataProvider` obligation. `make` must return a fresh provider
/// with no stored [`Widgets`]; each obligation group gets its own instance.
/// Change-feed obligations need [`run_with_feed`].
pub async fn run<P: DataProvider, F: Fn() -> P>(make: F) -> Report {
    let mut report = Report::default();
    let probe = make();
    let caps = probe.capabilities();
    if probe.capabilities() == caps {
        report.pass(ob::CAPABILITIES_STABLE);
    } else {
        report.fail(
            ob::CAPABILITIES_STABLE,
            format!("{:?}", probe.capabilities()),
            format!("{caps:?}"),
        );
    }

    let seeded = match seed(&probe).await {
        Ok(rows) => {
            report.pass(ob::SEED_CREATE);
            rows
        }
        Err(v) => {
            report.fail(ob::SEED_CREATE, v.observed, v.required);
            return report;
        }
    };
    report.record(ob::READ_GET_ONE, check_get_one(&probe, &seeded).await);
    report.record(
        ob::READ_GET_ONE_MISSING,
        check_get_one_missing(&probe, &seeded).await,
    );
    report.record(ob::READ_GET_MANY, check_get_many(&probe, &seeded).await);
    report.record(ob::QUERY_FILTER, check_filter(&probe, caps, &seeded).await);
    report.record(ob::QUERY_SORT, check_sort(&probe, caps, &seeded).await);
    report.record(
        ob::QUERY_SORT_NULLS,
        check_sort_nulls(&probe, caps, &seeded).await,
    );
    report.record(
        ob::QUERY_DRIFTED_ROWS,
        check_drifted_rows(&probe, caps).await,
    );
    match caps.pagination {
        PaginationMode::RandomAccess => {
            report.record(ob::WINDOW_RANGE, check_range(&probe, &seeded).await);
            report.skip(ob::WINDOW_CURSOR, "SequentialCursor not declared");
        }
        PaginationMode::SequentialCursor => {
            report.skip(ob::WINDOW_RANGE, "RandomAccess not declared");
            report.record(ob::WINDOW_CURSOR, check_cursor(&probe, &seeded).await);
        }
    }
    report.record(
        ob::CAPABILITY_COUNTING,
        check_counting(&probe, caps, &seeded).await,
    );
    report.record(
        ob::CAPABILITY_SEARCH,
        check_search(&probe, caps, &seeded).await,
    );

    let groups: [(&'static str, Group<P>); 7] = [
        (ob::MUTATION_UPDATE_SPARSE, |p, _, s| {
            Box::pin(check_update_sparse(p, s))
        }),
        (ob::MUTATION_UPDATE_MISSING, |p, _, s| {
            Box::pin(check_update_missing(p, s))
        }),
        (ob::CAPABILITY_CONDITIONAL_UPDATE, |p, c, s| {
            Box::pin(check_conditional(p, c, s))
        }),
        (ob::MUTATION_DELETE, |p, _, s| Box::pin(check_delete(p, s))),
        (ob::BULK_CREATE_MANY, |p, _, s| {
            Box::pin(check_create_many(p, s))
        }),
        (ob::BULK_UPDATE_MANY, |p, c, s| {
            Box::pin(check_update_many(p, c, s))
        }),
        (ob::BULK_DELETE_MANY, |p, c, s| {
            Box::pin(check_delete_many(p, c, s))
        }),
    ];
    for (obligation, check) in groups {
        let provider = make();
        let check = match seed(&provider).await {
            Ok(rows) => check(&provider, caps, &rows).await,
            Err(v) => Err(v),
        };
        report.record(obligation, check);
    }

    if caps.change_feed {
        report.skip(
            ob::CAPABILITY_CHANGE_FEED,
            "declared; exercised by run_with_feed",
        );
    } else {
        report.skip(ob::CAPABILITY_CHANGE_FEED, "not declared");
    }
    report
}

/// [`run`] with the drifted-row obligation additionally exercised in its exact
/// scripted form: one undecodable row appears in one window and every decodable
/// sibling must remain in `items`.
///
/// The report keeps the two drifted-row results distinct:
/// [`obligations::QUERY_DRIFTED_ROWS`] (from [`run`]) covers honesty on fully
/// decodable windows, while [`obligations::QUERY_DRIFTED_ROWS_SCRIPTED`] covers
/// containment of the scripted undecodable row. Neither overwrites the other,
/// so a Provider that passes the scripted mixed window but reports spurious
/// drift on a decodable window still fails.
///
/// Use this runner for test doubles implementing [`DriftedRowScript`]. Use
/// [`run`] for ordinary Providers; because the typed fixture cannot represent
/// an undecodable row through `create`, the ordinary form requires an empty
/// `drifted` list for the valid seeded window.
pub async fn run_with_scripted_drifted_row<P, F>(make: F) -> Report
where
    P: DataProvider + DriftedRowScript,
    F: Fn() -> P,
{
    let mut report = run(&make).await;
    let provider = make();
    let caps = provider.capabilities();
    let check = match seed(&provider).await {
        Ok(seeded) => check_scripted_drifted_rows(&provider, caps, &seeded).await,
        Err(v) => Err(v),
    };
    report.record(ob::QUERY_DRIFTED_ROWS_SCRIPTED, check);
    report
}

/// [`run_with_scripted_drifted_row`] plus the change-feed obligations of a
/// `SyncProvider`.
pub async fn run_with_feed_and_scripted_drifted_row<P, F>(make: F) -> Report
where
    P: SyncProvider + DriftedRowScript,
    F: Fn() -> P,
{
    let mut report = run_with_scripted_drifted_row(&make).await;
    report
        .results
        .retain(|r| r.obligation != ob::CAPABILITY_CHANGE_FEED);
    let provider = make();
    if provider.capabilities().change_feed {
        report.record(ob::CAPABILITY_CHANGE_FEED, check_feed(&provider).await);
    } else {
        report.skip(ob::CAPABILITY_CHANGE_FEED, "not declared");
    }
    report
}

/// [`run`] plus the change-feed obligations of a `SyncProvider`.
pub async fn run_with_feed<P: SyncProvider, F: Fn() -> P>(make: F) -> Report {
    let mut report = run(&make).await;
    report
        .results
        .retain(|r| r.obligation != ob::CAPABILITY_CHANGE_FEED);
    let provider = make();
    if provider.capabilities().change_feed {
        report.record(ob::CAPABILITY_CHANGE_FEED, check_feed(&provider).await);
    } else {
        report.skip(ob::CAPABILITY_CHANGE_FEED, "not declared");
    }
    report
}

/// Runs the `AuthProvider` obligations.
pub async fn run_auth<A: AuthProvider>(auth: &A) -> Report {
    let mut report = Report::default();
    match auth.check_session().await {
        Ok(_) => report.pass(ob::AUTH_CHECK_SESSION),
        Err(e) => report.fail(ob::AUTH_CHECK_SESSION, format!("{e:?}"), "Ok(Identity)"),
    }
    match auth.permission_hints().await {
        Ok(_) => report.pass(ob::AUTH_PERMISSION_HINTS),
        Err(e) => report.fail(
            ob::AUTH_PERMISSION_HINTS,
            format!("{e:?}"),
            "Ok(PermissionHints)",
        ),
    }
    report
}

type Group<P> = for<'a> fn(
    &'a P,
    Capabilities,
    &'a [WidgetRecord],
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<(), Violation>> + 'a>,
>;

fn expected_from(payload: &NewWidget) -> NewWidget {
    payload.clone()
}

fn body(row: &WidgetRecord) -> NewWidget {
    (row.1.clone(), row.2, row.3.clone())
}

fn names(rows: &[WidgetRecord]) -> Vec<String> {
    rows.iter().map(|r| r.1.clone()).collect()
}

fn missing_id(seeded: &[WidgetRecord]) -> u64 {
    seeded
        .iter()
        .map(|r| r.0)
        .max()
        .unwrap_or(0)
        .saturating_add(1000)
}

fn by_rank(rows: &[WidgetRecord], dir: SortDir) -> Vec<WidgetRecord> {
    let mut rows = rows.to_vec();
    rows.sort_by_key(|r| r.2);
    if dir == SortDir::Desc {
        rows.reverse();
    }
    rows
}

async fn seed<P: DataProvider>(provider: &P) -> Result<Vec<WidgetRecord>, Violation> {
    let mut rows = Vec::new();
    for payload in fixture::seed() {
        match provider.create::<Widgets>(&payload).await {
            Ok(row) => {
                ensure("created fields", body(&row), expected_from(&payload))?;
                rows.push(row);
            }
            Err(e) => return Err(violation(e, "Ok(created Widget)")),
        }
    }
    let ids: BTreeSet<u64> = rows.iter().map(|r| r.0).collect();
    ensure("distinct ids", ids.len(), rows.len())?;
    Ok(rows)
}

/// Reads every row of `query` through the declared pagination mode; returns
/// the rows and the first page's `total`.
async fn read_all<P: DataProvider>(
    provider: &P,
    caps: Capabilities,
    query: &Query<Widgets>,
) -> Result<(Vec<WidgetRecord>, Option<usize>), Violation> {
    match caps.pagination {
        PaginationMode::RandomAccess => {
            let page = provider
                .get_list(GetListParams {
                    query: query.clone(),
                    window: Window::Range {
                        offset: 0,
                        len: 1000,
                    },
                })
                .await
                .map_err(|e| violation(e, "Ok(page)"))?;
            Ok((page.items, page.total))
        }
        PaginationMode::SequentialCursor => {
            let mut rows = Vec::new();
            let mut after = None;
            let mut first_total = None;
            for page_no in 0..64 {
                let page = provider
                    .get_list(GetListParams {
                        query: query.clone(),
                        window: Window::Cursor { after, len: 3 },
                    })
                    .await
                    .map_err(|e| violation(e, "Ok(page)"))?;
                if page_no == 0 {
                    first_total = page.total;
                }
                let row_count = page.items.len() + page.drifted.len();
                if row_count > 3 {
                    return Err(violation(
                        format!("page of {row_count} rows"),
                        "at most len = 3 rows",
                    ));
                }
                let empty = row_count == 0;
                rows.extend(page.items);
                match page.next {
                    Some(next) if !empty => after = Some(next),
                    _ => return Ok((rows, first_total)),
                }
            }
            Err(violation(
                "cursor walk did not terminate after 64 pages",
                "a terminating walk",
            ))
        }
    }
}

async fn check_get_one<P: DataProvider>(
    provider: &P,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    for row in seeded {
        let got = provider
            .get_one::<Widgets>(row.0)
            .await
            .map_err(|e| violation(e, row))?;
        ensure("get_one", got, row.clone())?;
    }
    Ok(())
}

async fn check_get_one_missing<P: DataProvider>(
    provider: &P,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    match provider.get_one::<Widgets>(missing_id(seeded)).await {
        Err(DataError::NotFound) => Ok(()),
        other => Err(violation(other, "Err(NotFound)")),
    }
}

async fn check_get_many<P: DataProvider>(
    provider: &P,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let ids = [seeded[0].0, missing_id(seeded), seeded[2].0];
    let got = provider
        .get_many::<Widgets>(&ids)
        .await
        .map_err(|e| violation(e, "Ok(rows)"))?;
    let got: BTreeSet<WidgetRecord> = got.into_iter().collect();
    let want: BTreeSet<WidgetRecord> = [seeded[0].clone(), seeded[2].clone()].into();
    ensure("get_many ids [present, absent, present]", got, want)
}

async fn check_filter<P: DataProvider>(
    provider: &P,
    caps: Capabilities,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let query = Query::new()
        .filter(WidgetField::Rank, FilterOp::Gt, FilterValue::I64(4))
        .filter(
            WidgetField::Name,
            FilterOp::In,
            FilterValue::List(vec![
                FilterValue::Text("alpha one".into()),
                FilterValue::Text("gamma".into()),
                FilterValue::Text("beta".into()),
            ]),
        )
        .sort_by(WidgetField::Rank, SortDir::Asc);
    let (rows, _) = read_all(provider, caps, &query).await?;
    let want: Vec<WidgetRecord> = by_rank(seeded, SortDir::Asc)
        .into_iter()
        .filter(|r| r.2 > 4 && ["alpha one", "gamma", "beta"].contains(&r.1.as_str()))
        .collect();
    ensure("rank > 4 AND name IN [alpha one, gamma, beta]", rows, want)?;

    let query = Query::new()
        .filter(WidgetField::Note, FilterOp::IsNull, FilterValue::Null)
        .sort_by(WidgetField::Rank, SortDir::Asc);
    let (rows, _) = read_all(provider, caps, &query).await?;
    let want: Vec<WidgetRecord> = by_rank(seeded, SortDir::Asc)
        .into_iter()
        .filter(|r| r.3.is_none())
        .collect();
    ensure("note IS NULL", rows, want)
}

async fn check_sort<P: DataProvider>(
    provider: &P,
    caps: Capabilities,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    for dir in [SortDir::Asc, SortDir::Desc] {
        let (rows, _) = read_all(
            provider,
            caps,
            &Query::new().sort_by(WidgetField::Rank, dir),
        )
        .await?;
        ensure(&format!("sort rank {dir:?}"), rows, by_rank(seeded, dir))?;
    }
    Ok(())
}

async fn check_sort_nulls<P: DataProvider>(
    provider: &P,
    caps: Capabilities,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let nulls = seeded.iter().filter(|row| row.3.is_none()).count();
    let non_nulls = seeded.len() - nulls;
    for dir in [SortDir::Asc, SortDir::Desc] {
        let (rows, _) = read_all(
            provider,
            caps,
            &Query::new().sort_by(WidgetField::Note, dir),
        )
        .await?;
        let observed: Vec<bool> = rows.iter().map(|row| row.3.is_none()).collect();
        let mut required = vec![false; non_nulls];
        required.extend(std::iter::repeat_n(true, nulls));
        if dir == SortDir::Desc {
            required.reverse();
        }
        ensure(
            &format!("sort note {dir:?} null placement"),
            observed,
            required,
        )?;
    }
    Ok(())
}

async fn check_drifted_rows<P: DataProvider>(
    provider: &P,
    caps: Capabilities,
) -> Result<(), Violation> {
    let window = match caps.pagination {
        PaginationMode::RandomAccess => Window::Range { offset: 1, len: 3 },
        PaginationMode::SequentialCursor => Window::Cursor {
            after: None,
            len: 3,
        },
    };
    let page = provider
        .get_list(GetListParams {
            query: Query::<Widgets>::new().sort_by(WidgetField::Rank, SortDir::Asc),
            window,
        })
        .await
        .map_err(|e| violation(e, "Ok(page)"))?;
    ensure(
        "drifted rows in a decodable window",
        page.drifted.is_empty(),
        true,
    )
}

const SCRIPTED_DRIFT_MESSAGE: &str = "scripted undecodable row";

async fn check_scripted_drifted_rows<P>(
    provider: &P,
    caps: Capabilities,
    seeded: &[WidgetRecord],
) -> Result<(), Violation>
where
    P: DataProvider + DriftedRowScript,
{
    let ordered = by_rank(seeded, SortDir::Asc);
    let Some(target) = ordered.get(2).cloned() else {
        return Err(violation(ordered.len(), "at least 3 seeded rows"));
    };
    provider.script_undecodable_widget_row(
        2,
        Some(target.0),
        Some(WidgetField::Note),
        SCRIPTED_DRIFT_MESSAGE,
    );
    let (window, start): (Window, usize) = match caps.pagination {
        PaginationMode::RandomAccess => (Window::Range { offset: 1, len: 3 }, 1),
        PaginationMode::SequentialCursor => (
            Window::Cursor {
                after: None,
                len: 3,
            },
            0,
        ),
    };
    let page = provider
        .get_list(GetListParams {
            query: Query::<Widgets>::new().sort_by(WidgetField::Rank, SortDir::Asc),
            window,
        })
        .await
        .map_err(|e| violation(e, "Ok(page)"))?;
    let end = start.saturating_add(3).min(ordered.len());
    let expected_items: Vec<WidgetRecord> = (start..end)
        .filter(|index| *index != 2)
        .map(|index| ordered[index].clone())
        .collect();
    ensure(
        "siblings of a drifted row in items",
        page.items,
        expected_items,
    )?;
    let required = vec![DriftedRow {
        position: 2usize.saturating_sub(start),
        id: Some(target.0),
        field: Some("note"),
        message: SCRIPTED_DRIFT_MESSAGE.to_owned(),
    }];
    ensure("drifted row metadata", page.drifted, required)
}

async fn check_range<P: DataProvider>(
    provider: &P,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let ordered = by_rank(seeded, SortDir::Asc);
    for (offset, len) in [(0, 3), (2, 3), (5, 10), (7, 3)] {
        let window = Window::Range { offset, len };
        let page = provider
            .get_list(GetListParams {
                query: Query::<Widgets>::new().sort_by(WidgetField::Rank, SortDir::Asc),
                window: window.clone(),
            })
            .await
            .map_err(|e| violation(e, "Ok(page)"))?;
        let end = (offset + len).min(ordered.len());
        let want = ordered.get(offset..end).unwrap_or_default();
        ensure(&format!("{window:?} rows"), page.items, want.to_vec())?;
        ensure(
            &format!("{window:?} next under RandomAccess"),
            page.next.is_some(),
            false,
        )?;
    }
    Ok(())
}

async fn check_cursor<P: DataProvider>(
    provider: &P,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let caps = provider.capabilities();
    let (rows, _) = read_all(
        provider,
        caps,
        &Query::new().sort_by(WidgetField::Rank, SortDir::Asc),
    )
    .await?;
    ensure(
        "cursor walk rows (len 3)",
        rows,
        by_rank(seeded, SortDir::Asc),
    )
}

async fn check_counting<P: DataProvider>(
    provider: &P,
    caps: Capabilities,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let filtered = seeded.iter().filter(|r| r.2 > 4).count();
    for (query, count) in [
        (Query::<Widgets>::new(), seeded.len()),
        (
            Query::new().filter(WidgetField::Rank, FilterOp::Gt, FilterValue::I64(4)),
            filtered,
        ),
    ] {
        let window = match caps.pagination {
            PaginationMode::RandomAccess => Window::Range { offset: 0, len: 2 },
            PaginationMode::SequentialCursor => Window::Cursor {
                after: None,
                len: 2,
            },
        };
        let page = provider
            .get_list(GetListParams { query, window })
            .await
            .map_err(|e| violation(e, "Ok(page)"))?;
        let required = caps.counting.then_some(count);
        let context = if caps.counting {
            "total (counting declared)"
        } else {
            "total (counting not declared)"
        };
        ensure(context, page.total, required)?;
    }
    Ok(())
}

async fn check_search<P: DataProvider>(
    provider: &P,
    caps: Capabilities,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let query = Query::new()
        .search("alpha")
        .sort_by(WidgetField::Rank, SortDir::Asc);
    if !caps.search {
        let window = match caps.pagination {
            PaginationMode::RandomAccess => Window::Range { offset: 0, len: 10 },
            PaginationMode::SequentialCursor => Window::Cursor {
                after: None,
                len: 10,
            },
        };
        return match provider.get_list(GetListParams { query, window }).await {
            Err(DataError::UnsupportedQuery { .. }) => Ok(()),
            Ok(page) => Err(violation(
                format!(
                    "search undeclared but answered with {:?}",
                    names(&page.items)
                ),
                "Err(UnsupportedQuery)",
            )),
            Err(e) => Err(violation(e, "Err(UnsupportedQuery)")),
        };
    }
    let (rows, _) = read_all(provider, caps, &query).await?;
    let want: Vec<WidgetRecord> = by_rank(seeded, SortDir::Asc)
        .into_iter()
        .filter(|r| r.1.contains("alpha") || r.3.as_deref().is_some_and(|n| n.contains("alpha")))
        .collect();
    ensure("search \"alpha\" (search declared)", rows, want)
}

async fn check_update_sparse<P: DataProvider>(
    provider: &P,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let target = &seeded[0];
    let patch =
        UpdatePatch::<Widgets>::new().with(WidgetField::Name, FilterValue::Text("renamed".into()));
    let got = provider
        .update::<Widgets>(target.0, &patch, target)
        .await
        .map_err(|e| violation(e, "Ok(updated)"))?;
    let want = (target.0, "renamed".to_owned(), target.2, target.3.clone());
    ensure("update name only: returned", got, want.clone())?;
    let stored = provider
        .get_one::<Widgets>(target.0)
        .await
        .map_err(|e| violation(e, &want))?;
    ensure("update name only: stored", stored.clone(), want)?;

    let patch = UpdatePatch::<Widgets>::new().with(WidgetField::Note, FilterValue::Null);
    let got = provider
        .update::<Widgets>(target.0, &patch, &stored)
        .await
        .map_err(|e| violation(e, "Ok(updated)"))?;
    ensure(
        "update note := null",
        got,
        (stored.0, stored.1, stored.2, None),
    )
}

async fn check_update_missing<P: DataProvider>(
    provider: &P,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let id = missing_id(seeded);
    let previous = (id, "ghost".to_owned(), 0, None);
    let patch = UpdatePatch::<Widgets>::new().with(WidgetField::Rank, FilterValue::I64(1));
    match provider.update::<Widgets>(id, &patch, &previous).await {
        Err(MutationError::Data(DataError::NotFound)) => Ok(()),
        other => Err(violation(other, "Err(Data(NotFound))")),
    }
}

async fn check_conditional<P: DataProvider>(
    provider: &P,
    caps: Capabilities,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let id = seeded[1].0;
    let loaded = provider
        .get_one::<Widgets>(id)
        .await
        .map_err(|e| violation(e, "Ok(record)"))?;
    let first =
        UpdatePatch::<Widgets>::new().with(WidgetField::Name, FilterValue::Text("first".into()));
    let current = provider
        .update::<Widgets>(id, &first, &loaded)
        .await
        .map_err(|e| violation(e, "Ok(updated) for a fresh previous"))?;

    let raced =
        UpdatePatch::<Widgets>::new().with(WidgetField::Name, FilterValue::Text("raced".into()));
    let update = provider.update::<Widgets>(id, &raced, &loaded).await;
    if caps.conditional_update {
        if !matches!(update, Err(MutationError::Conflict)) {
            return Err(violation(
                update,
                "update: Err(Conflict) for a stale previous (conditional_update declared)",
            ));
        }
        let delete = provider.delete::<Widgets>(id, &loaded).await;
        if !matches!(delete, Err(MutationError::Conflict)) {
            return Err(violation(
                delete,
                "delete: Err(Conflict) for a stale previous (conditional_update declared)",
            ));
        }
        let stored = provider
            .get_one::<Widgets>(id)
            .await
            .map_err(|e| violation(e, &current))?;
        ensure("record after conflicts", stored, current)
    } else {
        if let Err(e) = update {
            return Err(violation(
                e,
                "update: Ok(updated) for a stale previous (conditional_update not declared)",
            ));
        }
        provider.delete::<Widgets>(id, &loaded).await.map_err(|e| {
            violation(
                e,
                "delete: Ok(()) for a stale previous (conditional_update not declared)",
            )
        })
    }
}

async fn check_delete<P: DataProvider>(
    provider: &P,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let target = &seeded[2];
    provider
        .delete::<Widgets>(target.0, target)
        .await
        .map_err(|e| violation(e, "Ok(())"))?;
    match provider.get_one::<Widgets>(target.0).await {
        Err(DataError::NotFound) => {}
        other => return Err(violation(other, "get_one after delete: Err(NotFound)")),
    }
    match provider.delete::<Widgets>(target.0, target).await {
        Err(MutationError::Data(DataError::NotFound)) => Ok(()),
        other => Err(violation(other, "second delete: Err(Data(NotFound))")),
    }
}

async fn check_create_many<P: DataProvider>(
    provider: &P,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let payloads: Vec<NewWidget> = vec![
        ("bulk a".into(), 101, None),
        ("bulk b".into(), 102, Some("b".into())),
        ("bulk c".into(), 103, None),
    ];
    let result = provider
        .create_many::<Widgets>(&payloads)
        .await
        .map_err(|e| violation(e, "Ok(BulkResult)"))?;
    let errors: Vec<usize> = result.errors.iter().map(|(i, _)| *i).collect();
    ensure("create_many error indices", errors, vec![])?;
    let ok: Vec<(usize, NewWidget)> = result.ok.iter().map(|(i, row)| (*i, body(row))).collect();
    let want: Vec<(usize, NewWidget)> = payloads.iter().map(expected_from).enumerate().collect();
    ensure("create_many ok items", ok, want)?;
    let ids: Vec<u64> = result.ok.iter().map(|(_, row)| row.0).collect();
    let fresh: BTreeSet<u64> = ids
        .iter()
        .copied()
        .filter(|id| seeded.iter().all(|r| r.0 != *id))
        .collect();
    ensure("create_many distinct new ids", fresh.len(), ids.len())?;
    let stored = provider
        .get_many::<Widgets>(&ids)
        .await
        .map_err(|e| violation(e, "Ok(rows)"))?;
    let stored: BTreeSet<WidgetRecord> = stored.into_iter().collect();
    let reported: BTreeSet<WidgetRecord> = result.ok.into_iter().map(|(_, row)| row).collect();
    ensure("create_many stored Records", stored, reported)
}

fn check_partial<T>(
    op: &str,
    result: &gpui_admin_core::provider::BulkResult<Widgets, T>,
) -> Result<(), Violation> {
    let ok: Vec<usize> = result.ok.iter().map(|(i, _)| *i).collect();
    let errors: Vec<String> = result
        .errors
        .iter()
        .map(|(i, e)| format!("{i}: {e:?}"))
        .collect();
    ensure(
        &format!("{op} [present, absent, present] ok indices"),
        ok,
        vec![0, 2],
    )?;
    ensure(
        &format!("{op} [present, absent, present] errors"),
        errors,
        vec!["1: Data(NotFound)".to_owned()],
    )
}

async fn check_update_many<P: DataProvider>(
    provider: &P,
    caps: Capabilities,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let ids = [seeded[3].0, missing_id(seeded), seeded[4].0];
    let patch = UpdatePatch::<Widgets>::new().with(WidgetField::Rank, FilterValue::I64(100));
    match provider.update_many::<Widgets>(&ids, &patch).await {
        Ok(result) => {
            check_partial("update_many", &result)?;
            for row in [&seeded[3], &seeded[4]] {
                let stored = provider
                    .get_one::<Widgets>(row.0)
                    .await
                    .map_err(|e| violation(e, row))?;
                ensure(
                    "update_many applied",
                    stored,
                    (row.0, row.1.clone(), 100, row.3.clone()),
                )?;
            }
            Ok(())
        }
        Err(MutationError::Data(DataError::UnsupportedQuery { .. })) if caps.conditional_update => {
            unchanged(provider, seeded).await
        }
        Err(e) => Err(violation(
            e,
            if caps.conditional_update {
                "Ok(per-item BulkResult) or a fail-fast Err(Data(UnsupportedQuery))"
            } else {
                "Ok(per-item BulkResult) (fail-fast needs conditional_update declared)"
            },
        )),
    }
}

async fn check_delete_many<P: DataProvider>(
    provider: &P,
    caps: Capabilities,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let ids = [seeded[5].0, missing_id(seeded), seeded[6].0];
    match provider.delete_many::<Widgets>(&ids).await {
        Ok(result) => {
            check_partial("delete_many", &result)?;
            for row in [&seeded[5], &seeded[6]] {
                match provider.get_one::<Widgets>(row.0).await {
                    Err(DataError::NotFound) => {}
                    other => {
                        return Err(violation(other, "get_one after delete_many: Err(NotFound)"));
                    }
                }
            }
            Ok(())
        }
        Err(MutationError::Data(DataError::UnsupportedQuery { .. })) if caps.conditional_update => {
            unchanged(provider, seeded).await
        }
        Err(e) => Err(violation(
            e,
            if caps.conditional_update {
                "Ok(per-item BulkResult) or a fail-fast Err(Data(UnsupportedQuery))"
            } else {
                "Ok(per-item BulkResult) (fail-fast needs conditional_update declared)"
            },
        )),
    }
}

/// A wholesale bulk `Err` means nothing was dispatched.
async fn unchanged<P: DataProvider>(
    provider: &P,
    seeded: &[WidgetRecord],
) -> Result<(), Violation> {
    let ids: Vec<u64> = seeded.iter().map(|r| r.0).collect();
    let got = provider
        .get_many::<Widgets>(&ids)
        .await
        .map_err(|e| violation(e, "Ok(rows)"))?;
    let got: BTreeSet<WidgetRecord> = got.into_iter().collect();
    let want: BTreeSet<WidgetRecord> = seeded.iter().cloned().collect();
    ensure("records after a fail-fast bulk Err", got, want)
}

/// Cooperative wait so an executor-driven feed can deliver before the check.
const FEED_DELIVERY_YIELDS: usize = 1024;

async fn yield_now() {
    let mut yielded = false;
    std::future::poll_fn(|cx| {
        if yielded {
            std::task::Poll::Ready(())
        } else {
            yielded = true;
            cx.waker().wake_by_ref();
            std::task::Poll::Pending
        }
    })
    .await;
}

async fn check_feed<P: SyncProvider>(provider: &P) -> Result<(), Violation> {
    let upserts: Arc<Mutex<Vec<WidgetRecord>>> = Arc::default();
    let sink_upserts = Arc::clone(&upserts);
    let sink = FeedSink::<Widgets>::new(move |event| {
        if let (FeedEvent::Upserted(row), Ok(mut upserts)) = (event, sink_upserts.lock()) {
            upserts.push(row);
        }
    });
    let subscription = provider
        .subscribe(sink)
        .await
        .map_err(|e| violation(e, "Ok(FeedSubscription)"))?;
    let created = provider
        .create::<Widgets>(&("fed".to_owned(), 42, None))
        .await
        .map_err(|e| violation(e, "Ok(created)"))?;
    let delivered = || upserts.lock().is_ok_and(|u| u.contains(&created));
    for _ in 0..FEED_DELIVERY_YIELDS {
        if delivered() {
            break;
        }
        yield_now().await;
    }
    let observed = match upserts.lock() {
        Ok(upserts) => upserts.clone(),
        Err(_) => Vec::new(),
    };
    drop(subscription);
    if observed.contains(&created) {
        Ok(())
    } else {
        Err(violation(
            format!("Upserted events {observed:?}"),
            format!("Upserted({created:?})"),
        ))
    }
}
