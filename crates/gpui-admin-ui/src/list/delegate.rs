//! Virtualized table delegate binding `gpui-component`'s [`TableDelegate`] to
//! a [`gpui_admin_core::replica::Replica`] [`QueryEntry`].
//!
//! Responsibilities:
//! - Reports `rows_count` from the entry's total (falling back to loaded length).
//! - Maintains a memoized visible-window slice so per-cell renders are O(1)
//!   within a frame and rebuild only on visible-range change or replica updates.
//! - Translates `visible_rows_changed` callbacks into deduplicated window
//!   demands (`FetchTicket<R>`) via `Replica::plan_demand`.
//! - Renders skeleton placeholders for unloaded rows within the same frame and
//!   one bounded error row for a contained per-record [`DriftError`] while
//!   sibling rows render normally.

use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{
    App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    SharedString, Stateful, Styled as _, TextAlign, Window, div, px,
};
use gpui_admin_core::provider::{Resource, Window as QueryWindow};
use gpui_admin_core::replica::{DriftError, FetchTicket, QueryKey, Replica};
use gpui_component::ActiveTheme as _;
use gpui_component::skeleton::Skeleton;
use gpui_component::table::{Column, TableDelegate, TableState};

/// Default number of rows pre-fetched above and below the visible viewport.
pub const DEFAULT_OVERSCAN: usize = 20;

/// Cell-text extractor function for a [`ListColumn`].
pub type CellFormatter<R> = Arc<dyn Fn(&<R as Resource>::Record) -> SharedString + Send + Sync>;

/// Column definition for a [`WindowedTableModel`] over resource `R`.
pub struct ListColumn<R: Resource> {
    /// Stable column key (typically the canonical field name).
    pub key: SharedString,
    /// Human-readable header label.
    pub name: SharedString,
    /// Initial column width.
    pub width: Pixels,
    /// Horizontal text alignment.
    pub align: TextAlign,
    cell_text: CellFormatter<R>,
}

impl<R: Resource> Clone for ListColumn<R> {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            name: self.name.clone(),
            width: self.width,
            align: self.align,
            cell_text: Arc::clone(&self.cell_text),
        }
    }
}

impl<R: Resource> ListColumn<R> {
    /// Creates a new column backed by `cell_text`.
    pub fn new(
        key: impl Into<SharedString>,
        name: impl Into<SharedString>,
        width: Pixels,
        cell_text: impl Fn(&R::Record) -> SharedString + Send + Sync + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            width,
            align: TextAlign::Left,
            cell_text: Arc::new(cell_text),
        }
    }

    /// Sets the column text alignment.
    #[must_use]
    pub fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Formats the cell value for `record`.
    pub fn format_cell(&self, record: &R::Record) -> SharedString {
        (self.cell_text)(record)
    }

    /// Converts this descriptor into a `gpui-component` [`Column`].
    pub fn to_table_column(&self) -> Column {
        let mut col = Column::new(self.key.clone(), self.name.clone());
        col.width = self.width;
        col.align = self.align;
        col
    }
}

/// View state for a single row index in the virtualized table.
pub enum RowView<R: Resource> {
    /// Record is installed (with any staged optimistic overlay applied).
    Loaded(Arc<R::Record>),
    /// Row has not yet settled into the replica; render a placeholder.
    Loading,
    /// Contained per-record drift fault (ADR-005); siblings remain usable.
    Drifted(DriftError),
}

impl<R: Resource> Clone for RowView<R> {
    fn clone(&self) -> Self {
        match self {
            Self::Loaded(arc) => Self::Loaded(Arc::clone(arc)),
            Self::Loading => Self::Loading,
            Self::Drifted(err) => Self::Drifted(err.clone()),
        }
    }
}

impl<R: Resource> std::fmt::Debug for RowView<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Loaded(_) => f.write_str("RowView::Loaded(..)"),
            Self::Loading => f.write_str("RowView::Loading"),
            Self::Drifted(err) => f.debug_tuple("RowView::Drifted").field(err).finish(),
        }
    }
}

/// Rendered cell payload for a `(row_ix, col_ix)` pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CellView {
    /// Formatted value from a loaded record.
    Value(SharedString),
    /// Skeleton placeholder for an unloaded row.
    Placeholder,
    /// Primary error cell (column 0) for a drifted record.
    DriftError {
        /// Optional field name attributed to the drift fault.
        field: Option<String>,
        /// Human-readable drift message.
        message: String,
    },
    /// Secondary columns on a drifted row so the error remains bounded to one row.
    DriftSpan,
}

/// Memoized slice of [`RowView`]s for the current visible range.
pub struct MemoizedWindow<R: Resource> {
    range: Range<usize>,
    generation: u64,
    rows: Vec<RowView<R>>,
}

impl<R: Resource> MemoizedWindow<R> {
    fn empty() -> Self {
        Self {
            range: 0..0,
            generation: 0,
            rows: Vec::new(),
        }
    }

    /// The row-index range currently cached in this memoized slice.
    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }

    /// Number of rows materialized in this slice.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether no rows are materialized in this slice.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    fn get(&self, row_ix: usize, generation: u64) -> Option<RowView<R>> {
        if self.generation != generation || !self.range.contains(&row_ix) {
            return None;
        }
        self.rows.get(row_ix - self.range.start).cloned()
    }
}

/// Headless windowed-table model binding a [`Replica`] and [`QueryKey`] to
/// virtualized table row counts, memoized visible-window views, and
/// demand-loading tickets.
pub struct WindowedTableModel<R: Resource> {
    replica: Arc<Mutex<Replica<R>>>,
    key: QueryKey<R>,
    columns: Vec<ListColumn<R>>,
    overscan: usize,
    generation: u64,
    last_visible_range: Range<usize>,
    memo: MemoizedWindow<R>,
}

impl<R: Resource> WindowedTableModel<R> {
    /// Creates a new model bound to `replica` and `key` with `columns`.
    pub fn new(
        replica: Arc<Mutex<Replica<R>>>,
        key: QueryKey<R>,
        columns: Vec<ListColumn<R>>,
    ) -> Self {
        Self {
            replica,
            key,
            columns,
            overscan: DEFAULT_OVERSCAN,
            generation: 1,
            last_visible_range: 0..0,
            memo: MemoizedWindow::empty(),
        }
    }

    /// Configures the overscan row count pre-fetched around the visible range.
    #[must_use]
    pub fn with_overscan(mut self, overscan: usize) -> Self {
        self.overscan = overscan;
        self
    }

    /// Shared handle to the backing [`Replica`].
    pub fn replica(&self) -> &Arc<Mutex<Replica<R>>> {
        &self.replica
    }

    /// The pinned [`QueryKey`] this model observes.
    pub fn key(&self) -> &QueryKey<R> {
        &self.key
    }

    /// Declared columns in display order.
    pub fn columns(&self) -> &[ListColumn<R>] {
        &self.columns
    }

    /// Current memoized-view generation.
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Last reported visible row range.
    pub fn last_visible_range(&self) -> Range<usize> {
        self.last_visible_range.clone()
    }

    /// Current memoized visible-window cache.
    pub fn memoized_window(&self) -> &MemoizedWindow<R> {
        &self.memo
    }

    /// Total row count for the table: the query entry's `total` when known,
    /// otherwise its `loaded_len`.
    pub fn rows_count(&self) -> usize {
        let guard = lock_replica(&self.replica);
        guard.entry(&self.key).map_or(0, |entry| {
            entry.total().unwrap_or_else(|| entry.loaded_len())
        })
    }

    /// Handles a visible-range update from the virtualized table.
    ///
    /// Immediately refreshes the memoized slice for `visible_range` (so
    /// unloaded rows render as placeholders in the same frame) and plans
    /// deduplicated window fetch tickets for any missing, non-in-flight rows
    /// within the overscanned range.
    pub fn on_visible_rows_changed(&mut self, visible_range: Range<usize>) -> Vec<FetchTicket<R>> {
        self.last_visible_range = visible_range.clone();
        if visible_range.is_empty() {
            self.memo = MemoizedWindow {
                range: 0..0,
                generation: self.generation,
                rows: Vec::new(),
            };
            return Vec::new();
        }

        let mut guard = lock_replica(&self.replica);
        self.memo = build_memo_locked(&guard, &self.key, self.generation, visible_range.clone());

        let total = guard
            .entry(&self.key)
            .and_then(gpui_admin_core::replica::QueryEntry::total);
        let demand_start = visible_range.start.saturating_sub(self.overscan);
        let mut demand_end = visible_range.end.saturating_add(self.overscan);
        if let Some(total) = total {
            demand_end = demand_end.min(total);
        }

        let demand_len = demand_end.saturating_sub(demand_start);
        if demand_len == 0 {
            return Vec::new();
        }

        guard.plan_demand(
            self.key.clone(),
            QueryWindow::Range {
                offset: demand_start,
                len: demand_len,
            },
        )
    }

    /// Invalidates the memoized visible slice after a replica install or
    /// overlay mutation and immediately rebuilds it for the last visible range.
    pub fn invalidate_view(&mut self) {
        self.generation = self.generation.saturating_add(1);
        let range = self.last_visible_range.clone();
        if range.is_empty() {
            self.memo = MemoizedWindow {
                range: 0..0,
                generation: self.generation,
                rows: Vec::new(),
            };
            return;
        }
        let guard = lock_replica(&self.replica);
        self.memo = build_memo_locked(&guard, &self.key, self.generation, range);
    }

    /// Returns the [`RowView`] at `row_ix`, serving from the memoized slice
    /// when `row_ix` falls inside it.
    pub fn row_view(&self, row_ix: usize) -> RowView<R> {
        if let Some(cached) = self.memo.get(row_ix, self.generation) {
            return cached;
        }
        let guard = lock_replica(&self.replica);
        lookup_row_locked(&guard, &self.key, row_ix)
    }

    /// Returns the [`CellView`] at `(row_ix, col_ix)`.
    pub fn cell_view(&self, row_ix: usize, col_ix: usize) -> CellView {
        match self.row_view(row_ix) {
            RowView::Loaded(record) => self.columns.get(col_ix).map_or_else(
                || CellView::Value(SharedString::new_static("")),
                |col| CellView::Value(col.format_cell(&record)),
            ),
            RowView::Loading => CellView::Placeholder,
            RowView::Drifted(err) => {
                if col_ix == 0 {
                    CellView::DriftError {
                        field: err.field().map(str::to_owned),
                        message: err.message().to_owned(),
                    }
                } else {
                    CellView::DriftSpan
                }
            }
        }
    }
}

fn build_memo_locked<R: Resource>(
    replica: &Replica<R>,
    key: &QueryKey<R>,
    generation: u64,
    range: Range<usize>,
) -> MemoizedWindow<R> {
    let len = range.end.saturating_sub(range.start);
    let mut rows = Vec::with_capacity(len);
    if let Some(entry) = replica.entry(key) {
        let store = replica.store();
        for row_ix in range.clone() {
            rows.push(match entry.row(row_ix, store) {
                Some(Ok(record)) => RowView::Loaded(record),
                Some(Err(err)) => RowView::Drifted(err),
                None => RowView::Loading,
            });
        }
    } else {
        rows.resize_with(len, || RowView::Loading);
    }
    MemoizedWindow {
        range,
        generation,
        rows,
    }
}

fn lock_replica<R: Resource>(replica: &Mutex<Replica<R>>) -> std::sync::MutexGuard<'_, Replica<R>> {
    replica.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lookup_row_locked<R: Resource>(
    replica: &Replica<R>,
    key: &QueryKey<R>,
    row_ix: usize,
) -> RowView<R> {
    let Some(entry) = replica.entry(key) else {
        return RowView::Loading;
    };
    match entry.row(row_ix, replica.store()) {
        Some(Ok(record)) => RowView::Loaded(record),
        Some(Err(err)) => RowView::Drifted(err),
        None => RowView::Loading,
    }
}

/// Callback invoked when [`ReplicaTableDelegate`] emits new [`FetchTicket`]s
/// in response to a visible-range change.
pub type DemandCallback<R> = Box<
    dyn FnMut(Vec<FetchTicket<R>>, &mut Window, &mut Context<TableState<ReplicaTableDelegate<R>>>),
>;

/// `gpui-component` [`TableDelegate`] backed by a [`WindowedTableModel`].
pub struct ReplicaTableDelegate<R: Resource> {
    model: WindowedTableModel<R>,
    on_demand: Option<DemandCallback<R>>,
}

impl<R: Resource> ReplicaTableDelegate<R> {
    /// Creates a new table delegate wrapping `model`.
    pub fn new(model: WindowedTableModel<R>) -> Self {
        Self {
            model,
            on_demand: None,
        }
    }

    /// Attaches a callback invoked whenever scrolling produces new
    /// [`FetchTicket`]s for unloaded rows.
    #[must_use]
    pub fn on_demand(
        mut self,
        callback: impl FnMut(Vec<FetchTicket<R>>, &mut Window, &mut Context<TableState<Self>>) + 'static,
    ) -> Self {
        self.on_demand = Some(Box::new(callback));
        self
    }

    /// Read-only access to the underlying [`WindowedTableModel`].
    pub fn model(&self) -> &WindowedTableModel<R> {
        &self.model
    }

    /// Mutable access to the underlying [`WindowedTableModel`].
    pub fn model_mut(&mut self) -> &mut WindowedTableModel<R> {
        &mut self.model
    }
}

impl<R: Resource> TableDelegate for ReplicaTableDelegate<R> {
    fn columns_count(&self, _cx: &App) -> usize {
        self.model.columns().len()
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.model.rows_count()
    }

    fn column(&self, col_ix: usize, _cx: &App) -> Column {
        self.model
            .columns()
            .get(col_ix)
            .map_or_else(Column::default, ListColumn::to_table_column)
    }

    fn render_tr(
        &mut self,
        row_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        let base = div().id(("row", row_ix));
        match self.model.row_view(row_ix) {
            RowView::Drifted(_) => base.bg(cx.theme().danger.opacity(0.12)),
            RowView::Loaded(_) | RowView::Loading => base,
        }
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        match self.model.cell_view(row_ix, col_ix) {
            CellView::Value(text) => div().w_full().truncate().child(text).into_any_element(),
            CellView::Placeholder => div()
                .w_full()
                .py_1()
                .child(Skeleton::new().h_3().w(px(96.0)).rounded_sm())
                .into_any_element(),
            CellView::DriftError { field, message } => {
                let summary = match field {
                    Some(field) => format!("Drift error ({field}): {message}"),
                    None => format!("Drift error: {message}"),
                };
                div()
                    .w_full()
                    .truncate()
                    .text_color(cx.theme().danger)
                    .child(summary)
                    .into_any_element()
            }
            CellView::DriftSpan => div()
                .w_full()
                .text_color(cx.theme().muted_foreground)
                .child("—")
                .into_any_element(),
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _cx: &App) -> Option<SharedString> {
        match self.model.cell_view(row_ix, col_ix) {
            CellView::Value(text) => Some(text),
            CellView::Placeholder => Some(SharedString::new_static("Loading")),
            CellView::DriftError { field, message } => {
                let summary = match field {
                    Some(field) => format!("Drift error ({field}): {message}"),
                    None => format!("Drift error: {message}"),
                };
                Some(SharedString::from(summary))
            }
            CellView::DriftSpan => None,
        }
    }

    fn cell_text(&self, row_ix: usize, col_ix: usize, _cx: &App) -> String {
        match self.model.cell_view(row_ix, col_ix) {
            CellView::Value(text) => text.to_string(),
            CellView::Placeholder | CellView::DriftSpan => String::new(),
            CellView::DriftError { field, message } => match field {
                Some(field) => format!("Drift error ({field}): {message}"),
                None => format!("Drift error: {message}"),
            },
        }
    }

    fn visible_rows_changed(
        &mut self,
        visible_range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        let tickets = self.model.on_visible_rows_changed(visible_range);
        if !tickets.is_empty()
            && let Some(callback) = self.on_demand.as_mut()
        {
            callback(tickets, window, cx);
        }
    }
}
