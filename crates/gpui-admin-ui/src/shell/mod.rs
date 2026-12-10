//! Workspace shell (R5): dock panel registry, placeholder restoration
//! (RSK-08), and layout persistence seam.

pub mod panel;

pub use panel::{
    PanelFactory, PlaceholderPanel, ResolvedLeaf, RestoredNode, ShellPanelRegistry,
    dock_state_to_panel_node, panel_node_to_dock_state,
};

#[cfg(test)]
mod roundtrip {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use serde_json::{Map, Value};

    use super::*;
    use crate::state_store::{
        CURRENT_FORMAT_VERSION, LayoutStore, LeafPanel, LoadOutcome, PLACEHOLDER_PANEL_KIND,
        PanelNode, SplitAxis, WindowGeometry, Workspace, WorkspaceLayoutFile,
    };

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_layout_path(tag: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        std::env::temp_dir()
            .join(format!("gpui-admin-shell-test-{pid}-{seq}"))
            .join(format!("{tag}.json"))
    }

    fn sample_tracer_layout() -> WorkspaceLayoutFile {
        let mut list_state = Map::new();
        list_state.insert("resource".to_owned(), Value::String("users".to_owned()));
        let mut edit_state = Map::new();
        edit_state.insert("resource".to_owned(), Value::String("users".to_owned()));
        edit_state.insert(
            "record_id".to_owned(),
            Value::String("00000000-0000-0000-0000-000000000001".to_owned()),
        );

        let root = PanelNode::horizontal_split(
            vec![
                PanelNode::leaf("list:users", Some(list_state)),
                PanelNode::leaf("edit:users", Some(edit_state)),
            ],
            vec![640.0, 400.0],
        );

        WorkspaceLayoutFile::new(
            vec![Workspace {
                id: "main".to_owned(),
                name: Some("Tracer".to_owned()),
                window: Some(WindowGeometry {
                    x: Some(100.0),
                    y: Some(80.0),
                    width: Some(1040.0),
                    height: Some(720.0),
                    display: None,
                }),
                root,
            }],
            Some("main".to_owned()),
        )
    }

    /// Validates a serialized layout JSON value against the committed
    /// `workspace-layout.schema.json` contract.
    fn assert_conforms_to_committed_schema(json: &Value) {
        let schema_str = include_str!("../../workspace-layout.schema.json");
        let schema: Value = serde_json::from_str(schema_str).expect("valid schema json");
        assert_eq!(
            schema.get("title").and_then(Value::as_str),
            Some("WorkspaceLayoutFile")
        );

        // Root checks: required = [format_version, workspaces], additionalProperties = false.
        let root_obj = json.as_object().expect("root must be object");
        let allowed_root = ["format_version", "active_workspace", "workspaces"];
        for key in root_obj.keys() {
            assert!(
                allowed_root.contains(&key.as_str()),
                "unexpected root property `{key}`"
            );
        }
        let version = root_obj
            .get("format_version")
            .and_then(Value::as_u64)
            .expect("format_version integer");
        assert!(version >= 1);

        if let Some(active) = root_obj.get("active_workspace") {
            assert!(active.is_string() || active.is_null());
        }

        let workspaces = root_obj
            .get("workspaces")
            .and_then(Value::as_array)
            .expect("workspaces array");
        for ws in workspaces {
            let ws_obj = ws.as_object().expect("workspace object");
            let allowed_ws = ["id", "name", "window", "root"];
            for key in ws_obj.keys() {
                assert!(
                    allowed_ws.contains(&key.as_str()),
                    "unexpected workspace property `{key}`"
                );
            }
            assert!(ws_obj.get("id").and_then(Value::as_str).is_some());
            if let Some(win) = ws_obj.get("window") {
                let win_obj = win.as_object().expect("window object");
                let allowed_win = ["x", "y", "width", "height", "display"];
                for key in win_obj.keys() {
                    assert!(
                        allowed_win.contains(&key.as_str()),
                        "unexpected window property `{key}`"
                    );
                }
            }
            assert_panel_node_conforms(ws_obj.get("root").expect("workspace root"));
        }
    }

    fn assert_panel_node_conforms(node: &Value) {
        let obj = node.as_object().expect("panel node must be object");
        let kind = obj
            .get("kind")
            .and_then(Value::as_str)
            .expect("panel node kind");
        match kind {
            "split" => {
                let allowed = ["kind", "axis", "sizes", "children"];
                for key in obj.keys() {
                    assert!(
                        allowed.contains(&key.as_str()),
                        "unexpected split key `{key}`"
                    );
                }
                let axis = obj.get("axis").and_then(Value::as_str).expect("split axis");
                assert!(axis == "horizontal" || axis == "vertical");
                let children = obj
                    .get("children")
                    .and_then(Value::as_array)
                    .expect("split children");
                assert_ne!(children.len(), 0);
                for child in children {
                    assert_panel_node_conforms(child);
                }
            }
            "tabs" => {
                let allowed = ["kind", "active_index", "children"];
                for key in obj.keys() {
                    assert!(
                        allowed.contains(&key.as_str()),
                        "unexpected tabs key `{key}`"
                    );
                }
                let children = obj
                    .get("children")
                    .and_then(Value::as_array)
                    .expect("tabs children");
                assert_ne!(children.len(), 0);
                for leaf in children {
                    assert_leaf_conforms(leaf);
                }
            }
            "panel" => assert_leaf_conforms(node),
            other => panic!("unexpected panel node kind `{other}`"),
        }
    }

    fn assert_leaf_conforms(leaf: &Value) {
        let obj = leaf.as_object().expect("leaf must be object");
        let allowed = ["kind", "panel_kind", "state"];
        for key in obj.keys() {
            assert!(
                allowed.contains(&key.as_str()),
                "unexpected leaf key `{key}`"
            );
        }
        assert_eq!(obj.get("kind").and_then(Value::as_str), Some("panel"));
        assert!(obj.get("panel_kind").and_then(Value::as_str).is_some());
        if let Some(state) = obj.get("state") {
            assert!(state.is_object() || state.is_null());
        }
    }

    #[test]
    fn layout_file_roundtrip_and_schema_conformance() {
        let path = temp_layout_path("workspaces");
        let store = LayoutStore::new(&path);
        let original = sample_tracer_layout();

        // Atomic save -> reload -> exact equality.
        store.save(&original).expect("save layout");
        assert!(path.exists());
        let loaded = store
            .load()
            .expect("load layout")
            .expect("layout file present");
        assert_eq!(loaded, LoadOutcome::Current(original.clone()));

        // Validate on-disk JSON against the committed workspace-layout.schema.json.
        let raw = std::fs::read_to_string(&path).expect("read saved file");
        let json: Value = serde_json::from_str(&raw).expect("parse saved json");
        assert_conforms_to_committed_schema(&json);

        // Verify schemars generates a schema matching the root contract.
        let generated = serde_json::to_value(LayoutStore::generated_schema()).expect("schema json");
        assert_eq!(
            generated.get("title").and_then(Value::as_str),
            Some("WorkspaceLayoutFile")
        );
        let props = generated
            .get("properties")
            .and_then(Value::as_object)
            .expect("schema properties");
        assert!(props.contains_key("format_version"));
        assert!(props.contains_key("active_workspace"));
        assert!(props.contains_key("workspaces"));

        // Verify PanelNode <-> DockAreaState roundtrip preserves split + leaf kinds.
        let dock_state = panel_node_to_dock_state(
            &original.workspaces[0].root,
            Some(CURRENT_FORMAT_VERSION as usize),
        );
        let restored_node = dock_state_to_panel_node(&dock_state);
        assert_eq!(restored_node, original.workspaces[0].root);

        // Cleanup temp dir.
        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn unknown_panel_kind_restores_as_placeholder_and_preserves_arrangement() {
        let mut registry = ShellPanelRegistry::new();
        registry.register("list:users", |_leaf, _area, _window, _cx| {
            unreachable!("headless plan test does not construct GPUI views")
        });
        registry.register("edit:users", |_leaf, _area, _window, _cx| {
            unreachable!("headless plan test does not construct GPUI views")
        });

        let mut extra_state = Map::new();
        extra_state.insert("tab".to_owned(), Value::String("metrics".to_owned()));
        let layout = PanelNode::horizontal_split(
            vec![
                PanelNode::leaf("list:users", None),
                PanelNode::tabs(
                    vec![
                        LeafPanel::new("edit:users", None),
                        LeafPanel::new("future:analytics", Some(extra_state.clone())),
                    ],
                    Some(1),
                ),
            ],
            vec![600.0, 400.0],
        );

        let restored = registry.resolve_plan(&layout);
        match &restored {
            RestoredNode::Split {
                axis,
                sizes,
                children,
            } => {
                assert_eq!(*axis, SplitAxis::Horizontal);
                assert_eq!(sizes, &[600.0, 400.0]);
                assert_eq!(children.len(), 2);
                assert!(matches!(
                    &children[0],
                    RestoredNode::Panel(ResolvedLeaf::Registered { panel_kind, .. })
                        if panel_kind == "list:users"
                ));
                match &children[1] {
                    RestoredNode::Tabs {
                        active_index,
                        children: tabs,
                    } => {
                        assert_eq!(*active_index, Some(1));
                        assert!(matches!(
                            &tabs[0],
                            ResolvedLeaf::Registered { panel_kind, .. } if panel_kind == "edit:users"
                        ));
                        assert!(matches!(
                            &tabs[1],
                            ResolvedLeaf::Placeholder {
                                original_kind,
                                preserved_state,
                                ..
                            } if original_kind == "future:analytics"
                                && preserved_state.as_ref() == Some(&extra_state)
                        ));
                    }
                    other => panic!("expected Tabs node, got {other:?}"),
                }
            }
            other => panic!("expected Split node, got {other:?}"),
        }

        // Dumping the restored tree back preserves the unknown panel kind without dropping it.
        assert_eq!(restored.dump(), layout);
    }

    #[test]
    fn unknown_format_version_degrades_totally_without_crashing() {
        let path = temp_layout_path("future-version");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create temp dir");
        }
        std::fs::write(&path, r#"{"format_version": 99, "workspaces": []}"#)
            .expect("write future version file");

        let store = LayoutStore::new(&path);
        let outcome = store
            .load()
            .expect("load should not error")
            .expect("file exists");

        match outcome {
            LoadOutcome::Degraded { layout, warnings } => {
                assert_eq!(layout.format_version, CURRENT_FORMAT_VERSION);
                assert_ne!(warnings.len(), 0);
                assert!(warnings[0].contains("99"));
                assert!(matches!(
                    &layout.workspaces[0].root,
                    PanelNode::Panel(body) if body.panel_kind == PLACEHOLDER_PANEL_KIND
                ));
            }
            LoadOutcome::Current(_) => panic!("expected degraded outcome for v99"),
        }

        // Backup file .bak-v99 was written alongside.
        let mut backup = path.as_os_str().to_os_string();
        backup.push(".bak-v99");
        assert!(PathBuf::from(backup).exists());

        if let Some(parent) = path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
    }
}
