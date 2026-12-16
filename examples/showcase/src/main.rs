//! Showcase binary for `gpui-admin`.
//!
//! Run with `cargo run -p showcase --features tracer` to launch the tracer
//! workspace hosting the virtualized `users` list panel split beside the
//! `users` edit panel, with R9 layout persistence and restoration on relaunch.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

#[cfg(not(feature = "tracer"))]
fn main() {
    eprintln!("Rebuild with `--features tracer` to run the gpui-admin tracer showcase.");
}

#[cfg(feature = "tracer")]
fn main() {
    tracer_app::run();
}

#[cfg(feature = "tracer")]
mod tracer_app {
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex, PoisonError};

    use gpui::{
        App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable,
        IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription, Window,
        WindowBounds, WindowOptions, div, px, size,
    };
    use gpui_admin_core::provider::{GetListResult, Query, Window as QueryWindow};
    use gpui_admin_core::replica::{FetchTicket, QueryKey, Replica};
    use gpui_admin_ui::list::CellView;
    use gpui_admin_ui::shell::{ShellPanelRegistry, dock_state_to_panel_node};
    use gpui_admin_ui::state_store::{
        CURRENT_FORMAT_VERSION, LayoutStore, PanelNode, WindowGeometry, Workspace,
        WorkspaceLayoutFile,
    };
    use gpui_component::Root;
    use gpui_component::dock::{
        BasePanel, DockArea, DockEvent, DockSkin, Panel, PanelEvent, PanelHandle,
    };
    use showcase::tracer::edit_panel::TracerUserEditPanel;
    use showcase::tracer::list_panel::{
        PANEL_KIND as LIST_PANEL_KIND, TracerUserListPanel, WindowFetcher,
    };
    use showcase::tracer::resource::{Users, seq_uuid};
    use showcase::tracer::schema::user::{User, UserStatus};
    use time::OffsetDateTime;
    use uuid::Uuid;

    const EDIT_PANEL_KIND: &str = "edit:users";
    const SYNTHETIC_TOTAL_USERS: usize = 100_000;
    const INITIAL_WINDOW_LEN: usize = 50;

    fn synthetic_user(index: usize) -> User {
        let idx = index as u64;
        let status = match index % 3 {
            0 => UserStatus::Active,
            1 => UserStatus::Invited,
            _ => UserStatus::Suspended,
        };
        User {
            id: seq_uuid(idx),
            org_id: Uuid::from_u128(100),
            name: format!("User {index:06}"),
            email: format!("user{index:06}@example.com"),
            status,
            last_seen_at: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    fn synthetic_fetcher() -> WindowFetcher {
        Arc::new(|ticket: &FetchTicket<Users>| {
            let (offset, len) = match ticket.window() {
                QueryWindow::Range { offset, len } => (*offset, *len),
                QueryWindow::Cursor { len, .. } => (0, *len),
            };
            let end = offset.saturating_add(len).min(SYNTHETIC_TOTAL_USERS);
            let items = (offset..end).map(synthetic_user).collect();
            Ok(GetListResult {
                items,
                total: Some(SYNTHETIC_TOTAL_USERS),
                next: None,
                drifted: Vec::new(),
            })
        })
    }

    fn default_layout() -> WorkspaceLayoutFile {
        let root = PanelNode::horizontal_split(
            vec![
                PanelNode::leaf(LIST_PANEL_KIND, None),
                PanelNode::leaf(EDIT_PANEL_KIND, None),
            ],
            vec![640.0, 400.0],
        );
        WorkspaceLayoutFile::new(
            vec![Workspace {
                id: "main".to_owned(),
                name: Some("Tracer".to_owned()),
                window: Some(WindowGeometry {
                    x: None,
                    y: None,
                    width: Some(1120.0),
                    height: Some(720.0),
                    display: None,
                }),
                root,
            }],
            Some("main".to_owned()),
        )
    }

    fn resolve_layout_path() -> PathBuf {
        if let Ok(custom) = std::env::var("GPUI_ADMIN_LAYOUT_PATH")
            && !custom.trim().is_empty()
        {
            return PathBuf::from(custom);
        }
        LayoutStore::default_path("gpui-admin-showcase")
            .unwrap_or_else(|_| PathBuf::from("workspaces.json"))
    }

    /// Dockable wrapper around [`TracerUserEditPanel`] for `"edit:users"`.
    struct TracerEditDockPanel {
        focus_handle: FocusHandle,
        inner: Entity<TracerUserEditPanel>,
    }

    impl TracerEditDockPanel {
        fn new(user: User, window: &mut Window, cx: &mut Context<Self>) -> Self {
            let inner = cx.new(|cx| TracerUserEditPanel::new(user, window, cx));
            Self {
                focus_handle: cx.focus_handle(),
                inner,
            }
        }
    }

    impl EventEmitter<PanelEvent> for TracerEditDockPanel {}

    impl Focusable for TracerEditDockPanel {
        fn focus_handle(&self, _cx: &App) -> FocusHandle {
            self.focus_handle.clone()
        }
    }

    impl BasePanel for TracerEditDockPanel {
        fn panel_name(&self) -> &'static str {
            EDIT_PANEL_KIND
        }
    }

    impl Panel for TracerEditDockPanel {
        fn title(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            SharedString::new_static("Edit User")
        }
    }

    impl Render for TracerEditDockPanel {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().p_4().child(self.inner.clone())
        }
    }

    struct TracerWorkspaceView {
        dock_area: Entity<DockArea>,
        _dock_skin: Rc<DockSkin>,
        _layout_sub: Subscription,
    }

    impl TracerWorkspaceView {
        fn new(
            store: &LayoutStore,
            registry: &ShellPanelRegistry,
            initial: &WorkspaceLayoutFile,
            restored_from_disk: bool,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> Self {
            let (dock_area, dock_skin) = DockSkin::dock_area(
                "tracer-main",
                Some(CURRENT_FORMAT_VERSION as usize),
                window,
                cx,
            );

            let workspace = initial
                .workspaces
                .first()
                .cloned()
                .unwrap_or_else(|| default_layout().workspaces.remove(0));
            let dock_layout =
                registry.build_dock_layout(&workspace.root, dock_area.downgrade(), window, cx);
            dock_area.update(cx, |area, cx| {
                area.set_center(dock_layout, window, cx);
            });

            if !restored_from_disk && let Err(err) = store.save(initial) {
                tracing::warn!(error = %err, "failed to save initial tracer layout");
            }

            let store_for_events = store.clone();
            let layout_sub = cx.subscribe(&dock_area, move |this, area, event: &DockEvent, cx| {
                if matches!(event, DockEvent::LayoutChanged) {
                    let dumped = area.read(cx).dump(cx);
                    let root_node = dock_state_to_panel_node(&dumped);
                    let file = WorkspaceLayoutFile::new(
                        vec![Workspace {
                            id: "main".to_owned(),
                            name: Some("Tracer".to_owned()),
                            window: None,
                            root: root_node,
                        }],
                        Some("main".to_owned()),
                    );
                    if let Err(err) = store_for_events.save(&file) {
                        tracing::warn!(error = %err, "failed to persist tracer layout");
                    } else {
                        tracing::info!(
                            path = %store_for_events.path().display(),
                            "persisted tracer dock layout"
                        );
                    }
                    let _ = this;
                }
            });

            tracing::info!(
                restored_from_disk,
                layout_path = %store.path().display(),
                "mounted tracer workspace dock"
            );
            eprintln!(
                "tracer_probe event=dock_mounted restored_from_disk={restored_from_disk} layout_path={}",
                store.path().display()
            );

            Self {
                dock_area,
                _dock_skin: dock_skin,
                _layout_sub: layout_sub,
            }
        }
    }

    impl Render for TracerWorkspaceView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.dock_area.clone())
        }
    }

    fn run_scroll_probe(
        panel: &Entity<TracerUserListPanel>,
        replica: &Arc<Mutex<Replica<Users>>>,
        fetcher: &WindowFetcher,
        target_row: usize,
        app: &mut App,
    ) {
        panel.update(app, |list_panel, cx| {
            let table = list_panel.table().clone();
            let tickets = table.update(cx, |state, _cx| {
                let model = state.delegate_mut().model_mut();
                let tickets = model.on_visible_rows_changed(target_row..target_row + 40);
                let before = model.cell_view(target_row, 0);
                eprintln!(
                    "tracer_probe event=scroll_unloaded row={target_row} before_settle={}",
                    format_cell_view(&before)
                );
                tickets
            });
            {
                let mut guard = replica.lock().unwrap_or_else(PoisonError::into_inner);
                for ticket in &tickets {
                    let res = fetcher(ticket);
                    let _ = guard.complete_fetch(ticket, res);
                }
            }
            list_panel.refresh(cx);
            table.read_with(cx, |state, _cx| {
                let after = state.delegate().model().cell_view(target_row, 0);
                eprintln!(
                    "tracer_probe event=scroll_settled row={target_row} after_settle={} tickets={}",
                    format_cell_view(&after),
                    tickets.len()
                );
            });
        });
    }

    fn format_cell_view(cell: &CellView) -> String {
        match cell {
            CellView::Placeholder => "placeholder".to_owned(),
            CellView::Value(v) => format!("value({v})"),
            CellView::DriftError { message, .. } => format!("drift({message})"),
            CellView::DriftSpan => "drift_span".to_owned(),
        }
    }

    fn build_panel_registry(
        replica: &Arc<Mutex<Replica<Users>>>,
        key: &QueryKey<Users>,
        fetcher: &WindowFetcher,
        mounted_list: &Arc<Mutex<Option<Entity<TracerUserListPanel>>>>,
    ) -> ShellPanelRegistry {
        let mut registry = ShellPanelRegistry::new();
        let list_replica = Arc::clone(replica);
        let list_key = key.clone();
        let list_fetcher = Arc::clone(fetcher);
        let mounted_slot = Arc::clone(mounted_list);
        registry.register(LIST_PANEL_KIND, move |_leaf, _area, window, cx| {
            let panel = cx.new(|cx| {
                TracerUserListPanel::new(
                    Arc::clone(&list_replica),
                    list_key.clone(),
                    Arc::clone(&list_fetcher),
                    window,
                    cx,
                )
            });
            if let Ok(mut slot) = mounted_slot.lock() {
                *slot = Some(panel.clone());
            }
            Arc::new(PanelHandle::new(panel))
        });
        registry.register(EDIT_PANEL_KIND, |_leaf, _area, window, cx| {
            let panel = cx.new(|cx| TracerEditDockPanel::new(synthetic_user(0), window, cx));
            Arc::new(PanelHandle::new(panel))
        });
        registry
    }

    pub fn run() {
        let layout_path = resolve_layout_path();
        let store = LayoutStore::new(layout_path);

        let (initial_layout, restored_from_disk) = match store.load() {
            Ok(Some(outcome)) => (outcome.into_layout(), true),
            Ok(None) => (default_layout(), false),
            Err(err) => {
                tracing::warn!(error = %err, "failed to read layout file; using default");
                (default_layout(), false)
            }
        };

        let replica = Arc::new(Mutex::new(Replica::<Users>::new(|u| u.id)));
        let key = QueryKey::from_query(&Query::new());
        let fetcher = synthetic_fetcher();

        // Seed initial window 0..50 out of 100,000 synthetic rows.
        {
            let mut guard = replica.lock().unwrap_or_else(PoisonError::into_inner);
            let tickets = guard.plan_demand(
                key.clone(),
                QueryWindow::Range {
                    offset: 0,
                    len: INITIAL_WINDOW_LEN,
                },
            );
            for ticket in tickets {
                let res = fetcher(&ticket);
                let _ = guard.complete_fetch(&ticket, res);
            }
        }

        let mounted_list: Arc<Mutex<Option<Entity<TracerUserListPanel>>>> =
            Arc::new(Mutex::new(None));
        let registry = build_panel_registry(&replica, &key, &fetcher, &mounted_list);

        let app = gpui_platform::application();
        app.run(move |cx: &mut App| {
            gpui_component::init(cx);
            registry.register_in_gpui(cx);

            let bounds = Bounds::centered(None, size(px(1120.0), px(720.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..WindowOptions::default()
            };

            let store_clone = store.clone();
            let registry_clone = registry.clone();
            let layout_clone = initial_layout.clone();

            let open_task = cx.open_window(options, move |window, cx| {
                let workspace_view = cx.new(|cx| {
                    TracerWorkspaceView::new(
                        &store_clone,
                        &registry_clone,
                        &layout_clone,
                        restored_from_disk,
                        window,
                        cx,
                    )
                });
                cx.new(|cx| Root::new(workspace_view, window, cx))
            });
            let probe_scroll = std::env::var("GPUI_ADMIN_PROBE_SCROLL")
                .ok()
                .and_then(|s| s.parse::<usize>().ok());
            let mounted_for_probe = Arc::clone(&mounted_list);
            let replica_for_probe = Arc::clone(&replica);
            let fetcher_for_probe = Arc::clone(&fetcher);

            cx.spawn(async move |cx| {
                if let Err(err) = open_task.await {
                    eprintln!("failed to open tracer window: {err:?}");
                    cx.update(|app| app.quit());
                    return;
                }
                if let Some(target_row) = probe_scroll {
                    let panel_opt = mounted_for_probe.lock().ok().and_then(|slot| slot.clone());
                    cx.update(|app| {
                        if let Some(panel) = panel_opt {
                            run_scroll_probe(
                                &panel,
                                &replica_for_probe,
                                &fetcher_for_probe,
                                target_row,
                                app,
                            );
                        }
                        app.quit();
                    });
                }
            })
            .detach();
        });
    }
}
