//! Tracer list panel wiring [`ReplicaTableDelegate<Users>`] to
//! `gpui-component`'s virtualized [`Table`].

use std::sync::{Arc, Mutex, PoisonError};

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Window, div, px,
};
use gpui_admin_core::provider::{DataError, GetListResult, Window as QueryWindow};
use gpui_admin_core::replica::{FetchTicket, QueryKey, Replica};
use gpui_admin_ui::list::{ListColumn, ReplicaTableDelegate, WindowedTableModel};
use gpui_component::dock::{BasePanel, Panel, PanelEvent};
use gpui_component::table::{DataTable, TableState};

use super::resource::Users;
use super::schema::user::User;

/// Registry panel kind string for the tracer users list panel.
pub const PANEL_KIND: &str = "list:users";

/// Synchronous window fetcher used by the tracer list panel to resolve
/// demand-loaded slices from a backing store or mock provider.
pub type WindowFetcher =
    Arc<dyn Fn(&FetchTicket<Users>) -> Result<GetListResult<Users>, DataError> + Send + Sync>;

/// Canonical columns for the tracer `users` list view.
pub fn tracer_user_columns() -> Vec<ListColumn<Users>> {
    vec![
        ListColumn::new("name", "Name", px(180.0), |u: &User| {
            SharedString::from(u.name.clone())
        }),
        ListColumn::new("email", "Email", px(220.0), |u: &User| {
            SharedString::from(u.email.clone())
        }),
        ListColumn::new("status", "Status", px(110.0), |u: &User| {
            SharedString::new_static(u.status.as_str())
        }),
        ListColumn::new("id", "ID", px(260.0), |u: &User| {
            SharedString::from(u.id.to_string())
        }),
    ]
}

/// GPUI dockable panel hosting the virtualized tracer `users` table.
pub struct TracerUserListPanel {
    focus_handle: FocusHandle,
    table: Entity<TableState<ReplicaTableDelegate<Users>>>,
    replica: Arc<Mutex<Replica<Users>>>,
    key: QueryKey<Users>,
}

impl TracerUserListPanel {
    /// Creates a new tracer list panel bound to `replica` and `key`.
    ///
    /// When the user scrolls into an unloaded region, `fetcher` resolves the
    /// demanded [`FetchTicket`]s asynchronously on a background task, installs
    /// the rows into `replica`, invalidates the memoized view, and notifies
    /// the table to re-render.
    pub fn new(
        replica: Arc<Mutex<Replica<Users>>>,
        key: QueryKey<Users>,
        fetcher: WindowFetcher,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let model =
            WindowedTableModel::new(Arc::clone(&replica), key.clone(), tracer_user_columns());
        let demand_replica = Arc::clone(&replica);
        let delegate = ReplicaTableDelegate::new(model).on_demand(move |tickets, _window, cx| {
            let replica_ref = Arc::clone(&demand_replica);
            let fetcher_ref = Arc::clone(&fetcher);
            cx.spawn(async move |table, cx| {
                for ticket in tickets {
                    let result = fetcher_ref(&ticket);
                    let settled = {
                        let mut guard = replica_ref.lock().unwrap_or_else(PoisonError::into_inner);
                        guard.complete_fetch(&ticket, result)
                    };
                    if let Err(err) = settled {
                        tracing::warn!(error = %err, "tracer list window fetch failed");
                    }
                }
                let _ = table.update(cx, |state, cx| {
                    state.delegate_mut().model_mut().invalidate_view();
                    cx.notify();
                });
            })
            .detach();
        });

        let table = cx.new(|cx| TableState::new(delegate, window, cx));
        Self {
            focus_handle: cx.focus_handle(),
            table,
            replica,
            key,
        }
    }

    /// Underlying table state entity.
    pub fn table(&self) -> &Entity<TableState<ReplicaTableDelegate<Users>>> {
        &self.table
    }

    /// Shared handle to the backing [`Replica<Users>`].
    pub fn replica(&self) -> &Arc<Mutex<Replica<Users>>> {
        &self.replica
    }

    /// The pinned [`QueryKey<Users>`] displayed by this panel.
    pub fn key(&self) -> &QueryKey<Users> {
        &self.key
    }

    /// Invalidates the table's memoized view (e.g. after an external overlay
    /// change) and schedules a redraw.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.table.update(cx, |state, cx| {
            state.delegate_mut().model_mut().invalidate_view();
            cx.notify();
        });
    }

    /// Programmatically scrolls the table to `row_ix` (used by probes/tests).
    pub fn scroll_to_row(&mut self, row_ix: usize, cx: &mut Context<Self>) {
        self.table.update(cx, |state, cx| {
            state.scroll_to_row(row_ix, cx);
        });
    }

    /// Helper that builds a `Window::Range` demand for probing unloaded slices.
    pub fn range_window(offset: usize, len: usize) -> QueryWindow {
        QueryWindow::Range { offset, len }
    }
}

impl EventEmitter<PanelEvent> for TracerUserListPanel {}

impl Focusable for TracerUserListPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for TracerUserListPanel {
    fn panel_name(&self) -> &'static str {
        PANEL_KIND
    }
}

impl Panel for TracerUserListPanel {
    fn title(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        SharedString::new_static("Users")
    }
}

impl Render for TracerUserListPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(DataTable::new(&self.table))
    }
}
