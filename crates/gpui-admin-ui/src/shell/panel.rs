//! Dock panel registry, placeholder-panel fallback (RSK-08), and conversions
//! between the persisted [`PanelNode`] schema and `gpui-component`'s dock
//! layout/state types.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    App, AppContext as _, Axis, Context, EventEmitter, FocusHandle, Focusable, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, WeakEntity, Window, div, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::dock::{
    BasePanel, BasePanelView, DockArea, DockAreaState, DockLayout, Panel, PanelEvent, PanelHandle,
    PanelInfo, PanelState, register_panel,
};
use serde_json::{Map, Value};

use crate::state_store::{
    LeafPanel, LeafPanelBody, PLACEHOLDER_PANEL_KIND, PanelNode, SplitAxis, SplitNode, TabsNode,
};

/// Inert placeholder panel rendered whenever a persisted `panel_kind` is
/// unregistered or a layout degrades under total restoration (RSK-08).
pub struct PlaceholderPanel {
    focus_handle: FocusHandle,
    original_kind: String,
    reason: String,
    preserved_state: Option<Map<String, Value>>,
}

impl PlaceholderPanel {
    /// Creates an inert placeholder panel preserving `original_kind` and its
    /// persisted state payload.
    pub fn new(
        original_kind: impl Into<String>,
        reason: impl Into<String>,
        preserved_state: Option<Map<String, Value>>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            original_kind: original_kind.into(),
            reason: reason.into(),
            preserved_state,
        }
    }

    /// The original `panel_kind` string that could not be resolved.
    pub fn original_kind(&self) -> &str {
        &self.original_kind
    }

    /// Human-readable reason explaining why this placeholder is shown.
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Preserved state object from the persisted layout.
    pub fn preserved_state(&self) -> Option<&Map<String, Value>> {
        self.preserved_state.as_ref()
    }
}

impl EventEmitter<PanelEvent> for PlaceholderPanel {}

impl Focusable for PlaceholderPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for PlaceholderPanel {
    fn panel_name(&self) -> &'static str {
        PLACEHOLDER_PANEL_KIND
    }

    fn dump(&self, _cx: &App) -> PanelState {
        let mut payload = Map::new();
        payload.insert(
            "original_kind".to_owned(),
            Value::String(self.original_kind.clone()),
        );
        payload.insert("reason".to_owned(), Value::String(self.reason.clone()));
        if let Some(state) = &self.preserved_state {
            payload.insert("preserved_state".to_owned(), Value::Object(state.clone()));
        }
        PanelState {
            panel_name: self.original_kind.clone(),
            children: Vec::new(),
            info: PanelInfo::panel(Value::Object(payload)),
        }
    }
}

impl Panel for PlaceholderPanel {
    fn title(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        SharedString::from(format!("Unavailable: {}", self.original_kind))
    }
}

impl Render for PlaceholderPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .p_4()
            .text_color(cx.theme().muted_foreground)
            .child(format!("Unavailable panel: {}", self.original_kind))
            .child(self.reason.clone())
    }
}

/// Factory closure reconstructing a live GPUI dock panel from a persisted
/// [`LeafPanelBody`].
pub type PanelFactory = Arc<
    dyn Fn(&LeafPanelBody, WeakEntity<DockArea>, &mut Window, &mut App) -> Arc<dyn BasePanelView>
        + Send
        + Sync,
>;

/// Registry mapping `panel_kind` strings (Routing airlock entry 2) to panel
/// factories, with total restoration via [`PlaceholderPanel`] for unknown kinds.
#[derive(Clone, Default)]
pub struct ShellPanelRegistry {
    factories: HashMap<String, PanelFactory>,
}

impl ShellPanelRegistry {
    /// Creates an empty panel registry.
    pub fn new() -> Self {
        Self {
            factories: HashMap::new(),
        }
    }

    /// Registers a factory for `panel_kind`.
    pub fn register<F>(&mut self, panel_kind: impl Into<String>, factory: F)
    where
        F: Fn(
                &LeafPanelBody,
                WeakEntity<DockArea>,
                &mut Window,
                &mut App,
            ) -> Arc<dyn BasePanelView>
            + Send
            + Sync
            + 'static,
    {
        self.factories.insert(panel_kind.into(), Arc::new(factory));
    }

    /// Whether `panel_kind` is registered.
    pub fn contains(&self, panel_kind: &str) -> bool {
        self.factories.contains_key(panel_kind)
    }

    /// Number of registered panel kinds.
    pub fn len(&self) -> usize {
        self.factories.len()
    }

    /// Whether no panel kinds are registered.
    pub fn is_empty(&self) -> bool {
        self.factories.is_empty()
    }

    /// Registers every panel kind in this registry with `gpui-component`'s
    /// global [`PanelRegistry`](gpui_component::dock::PanelRegistry) so
    /// `DockArea::load` can reconstruct them directly.
    pub fn register_in_gpui(&self, cx: &mut App) {
        for (kind, factory) in &self.factories {
            let factory_ref = Arc::clone(factory);
            let kind_owned = kind.clone();
            register_panel(cx, kind, move |ctx, window, cx| {
                let state = match ctx.info() {
                    PanelInfo::Panel(Value::Object(map)) => Some(map.clone()),
                    _ => None,
                };
                let leaf = LeafPanelBody {
                    panel_kind: kind_owned.clone(),
                    state,
                };
                factory_ref(&leaf, ctx.dock_area(), window, cx)
            });
        }
    }

    /// Resolves a single [`LeafPanelBody`] into a live [`BasePanelView`],
    /// substituting an inert [`PlaceholderPanel`] if `panel_kind` is unknown.
    pub fn resolve_leaf(
        &self,
        leaf: &LeafPanelBody,
        dock_area: WeakEntity<DockArea>,
        window: &mut Window,
        cx: &mut App,
    ) -> Arc<dyn BasePanelView> {
        if let Some(factory) = self.factories.get(&leaf.panel_kind) {
            return factory(leaf, dock_area, window, cx);
        }
        let reason = format!("panel kind `{}` is not registered", leaf.panel_kind);
        let placeholder = cx.new(|cx| {
            PlaceholderPanel::new(leaf.panel_kind.clone(), reason, leaf.state.clone(), cx)
        });
        Arc::new(PanelHandle::new(placeholder))
    }

    /// Builds a live `gpui-component` [`DockLayout`] from a persisted
    /// [`PanelNode`] tree using this registry.
    pub fn build_dock_layout(
        &self,
        node: &PanelNode,
        dock_area: WeakEntity<DockArea>,
        window: &mut Window,
        cx: &mut App,
    ) -> DockLayout {
        match node {
            PanelNode::Split(split) => {
                let mut layout = match split.axis {
                    SplitAxis::Horizontal => DockLayout::h_split(),
                    SplitAxis::Vertical => DockLayout::v_split(),
                };
                for (ix, child) in split.children.iter().enumerate() {
                    let child_layout = self.build_dock_layout(child, dock_area.clone(), window, cx);
                    #[allow(clippy::cast_possible_truncation)]
                    let size = split.sizes.get(ix).map(|s| px(*s as f32));
                    layout = layout.child(child_layout, size);
                }
                layout
            }
            PanelNode::Tabs(tabs) => {
                let mut layout = DockLayout::tabs();
                for leaf in &tabs.children {
                    let body = LeafPanelBody {
                        panel_kind: leaf.panel_kind.clone(),
                        state: leaf.state.clone(),
                    };
                    let view = self.resolve_leaf(&body, dock_area.clone(), window, cx);
                    layout = layout.panel_view(view, cx);
                }
                if let Some(active) = tabs.active_index {
                    layout = layout.active_index(active);
                }
                layout
            }
            PanelNode::Tiles(tiles) => {
                let mut layout = DockLayout::tabs();
                for tile in &tiles.children {
                    let body = LeafPanelBody {
                        panel_kind: tile.panel.panel_kind.clone(),
                        state: tile.panel.state.clone(),
                    };
                    let view = self.resolve_leaf(&body, dock_area.clone(), window, cx);
                    layout = layout.panel_view(view, cx);
                }
                layout
            }
            PanelNode::Panel(leaf) => {
                let view = self.resolve_leaf(leaf, dock_area, window, cx);
                DockLayout::tabs().panel_view(view, cx)
            }
        }
    }

    /// Headless restoration plan resolving a [`PanelNode`] tree against
    /// registered panel kinds without requiring a GPU window.
    pub fn resolve_plan(&self, node: &PanelNode) -> RestoredNode {
        match node {
            PanelNode::Split(split) => RestoredNode::Split {
                axis: split.axis,
                sizes: split.sizes.clone(),
                children: split
                    .children
                    .iter()
                    .map(|child| self.resolve_plan(child))
                    .collect(),
            },
            PanelNode::Tabs(tabs) => RestoredNode::Tabs {
                active_index: tabs.active_index,
                children: tabs
                    .children
                    .iter()
                    .map(|leaf| self.resolve_leaf_plan(&leaf.panel_kind, leaf.state.clone()))
                    .collect(),
            },
            PanelNode::Tiles(tiles) => RestoredNode::Tabs {
                active_index: Some(0),
                children: tiles
                    .children
                    .iter()
                    .map(|tile| {
                        self.resolve_leaf_plan(&tile.panel.panel_kind, tile.panel.state.clone())
                    })
                    .collect(),
            },
            PanelNode::Panel(leaf) => {
                RestoredNode::Panel(self.resolve_leaf_plan(&leaf.panel_kind, leaf.state.clone()))
            }
        }
    }

    fn resolve_leaf_plan(
        &self,
        panel_kind: &str,
        state: Option<Map<String, Value>>,
    ) -> ResolvedLeaf {
        if self.factories.contains_key(panel_kind) {
            ResolvedLeaf::Registered {
                panel_kind: panel_kind.to_owned(),
                state,
            }
        } else {
            ResolvedLeaf::Placeholder {
                original_kind: panel_kind.to_owned(),
                reason: format!("panel kind `{panel_kind}` is not registered"),
                preserved_state: state,
            }
        }
    }
}

/// Headless representation of a restored leaf panel.
#[derive(Clone, Debug, PartialEq)]
pub enum ResolvedLeaf {
    /// Matched a registered `panel_kind`.
    Registered {
        /// Registered panel kind.
        panel_kind: String,
        /// Panel-owned state payload.
        state: Option<Map<String, Value>>,
    },
    /// Unknown `panel_kind` restored as an inert placeholder (RSK-08).
    Placeholder {
        /// Unrecognized panel kind preserved for round-trips.
        original_kind: String,
        /// Human-readable reason.
        reason: String,
        /// Preserved state payload.
        preserved_state: Option<Map<String, Value>>,
    },
}

impl ResolvedLeaf {
    /// Converts this resolved leaf back into a persisted [`LeafPanel`].
    pub fn to_leaf_panel(&self) -> LeafPanel {
        match self {
            Self::Registered { panel_kind, state } => LeafPanel::new(panel_kind, state.clone()),
            Self::Placeholder {
                original_kind,
                preserved_state,
                ..
            } => LeafPanel::new(original_kind, preserved_state.clone()),
        }
    }
}

/// Headless restored panel tree produced by [`ShellPanelRegistry::resolve_plan`].
#[derive(Clone, Debug, PartialEq)]
pub enum RestoredNode {
    /// Split container.
    Split {
        /// Split axis.
        axis: SplitAxis,
        /// Child sizes.
        sizes: Vec<f64>,
        /// Restored children.
        children: Vec<Self>,
    },
    /// Tabbed container.
    Tabs {
        /// Active tab index.
        active_index: Option<usize>,
        /// Restored tabs.
        children: Vec<ResolvedLeaf>,
    },
    /// Single leaf panel.
    Panel(ResolvedLeaf),
}

impl RestoredNode {
    /// Dumps the restored tree back into a persisted [`PanelNode`], preserving
    /// both registered panels and placeholder panel identities.
    pub fn dump(&self) -> PanelNode {
        match self {
            Self::Split {
                axis,
                sizes,
                children,
            } => PanelNode::Split(SplitNode {
                axis: *axis,
                sizes: sizes.clone(),
                children: children.iter().map(Self::dump).collect(),
            }),
            Self::Tabs {
                active_index,
                children,
            } => PanelNode::Tabs(TabsNode {
                active_index: *active_index,
                children: children.iter().map(ResolvedLeaf::to_leaf_panel).collect(),
            }),
            Self::Panel(leaf) => PanelNode::Panel(leaf.to_leaf_panel().into_body()),
        }
    }
}

/// Converts a schema [`PanelNode`] into `gpui-component`'s [`DockAreaState`].
pub fn panel_node_to_dock_state(node: &PanelNode, version: Option<usize>) -> DockAreaState {
    DockAreaState {
        version,
        center: panel_node_to_panel_state(node),
        left_dock: None,
        right_dock: None,
        bottom_dock: None,
    }
}

/// Converts a `gpui-component` [`DockAreaState`] back into a schema [`PanelNode`].
pub fn dock_state_to_panel_node(state: &DockAreaState) -> PanelNode {
    panel_state_to_panel_node(&state.center)
}

fn panel_node_to_panel_state(node: &PanelNode) -> PanelState {
    match node {
        PanelNode::Split(split) => {
            let axis = match split.axis {
                SplitAxis::Horizontal => Axis::Horizontal,
                SplitAxis::Vertical => Axis::Vertical,
            };
            #[allow(clippy::cast_possible_truncation)]
            let sizes = split.sizes.iter().map(|s| px(*s as f32)).collect();
            PanelState {
                panel_name: "Stack".to_owned(),
                children: split
                    .children
                    .iter()
                    .map(panel_node_to_panel_state)
                    .collect(),
                info: PanelInfo::stack(sizes, axis),
            }
        }
        PanelNode::Tabs(tabs) => PanelState {
            panel_name: "TabPanel".to_owned(),
            children: tabs
                .children
                .iter()
                .map(|leaf| PanelState {
                    panel_name: leaf.panel_kind.clone(),
                    children: Vec::new(),
                    info: PanelInfo::panel(leaf.state.clone().map_or(Value::Null, Value::Object)),
                })
                .collect(),
            info: PanelInfo::tabs(tabs.active_index.unwrap_or(0)),
        },
        PanelNode::Tiles(tiles) => PanelState {
            panel_name: "TabPanel".to_owned(),
            children: tiles
                .children
                .iter()
                .map(|tile| PanelState {
                    panel_name: tile.panel.panel_kind.clone(),
                    children: Vec::new(),
                    info: PanelInfo::panel(
                        tile.panel.state.clone().map_or(Value::Null, Value::Object),
                    ),
                })
                .collect(),
            info: PanelInfo::tabs(0),
        },
        PanelNode::Panel(leaf) => PanelState {
            panel_name: leaf.panel_kind.clone(),
            children: Vec::new(),
            info: PanelInfo::panel(leaf.state.clone().map_or(Value::Null, Value::Object)),
        },
    }
}

fn panel_state_to_panel_node(state: &PanelState) -> PanelNode {
    match &state.info {
        PanelInfo::Stack { sizes, axis } => {
            let split_axis = if *axis == 0 {
                SplitAxis::Horizontal
            } else {
                SplitAxis::Vertical
            };
            let sizes_f64 = sizes.iter().map(|s| f64::from(f32::from(*s))).collect();
            let children = state
                .children
                .iter()
                .map(panel_state_to_panel_node)
                .collect();
            PanelNode::Split(SplitNode {
                axis: split_axis,
                sizes: sizes_f64,
                children,
            })
        }
        PanelInfo::Tabs { active_index } => {
            if state.children.len() == 1 && *active_index == 0 {
                // Single-panel tab group collapses cleanly to a leaf panel if
                // its child is a leaf.
                if let Some(child) = state.children.first()
                    && matches!(child.info, PanelInfo::Panel(_))
                {
                    return panel_state_to_panel_node(child);
                }
            }
            let children = state.children.iter().map(panel_state_to_leaf).collect();
            PanelNode::Tabs(TabsNode {
                active_index: Some(*active_index),
                children,
            })
        }
        PanelInfo::Panel(value) => {
            let map = match value {
                Value::Object(obj) => Some(obj.clone()),
                _ => None,
            };
            PanelNode::Panel(LeafPanelBody {
                panel_kind: state.panel_name.clone(),
                state: map,
            })
        }
    }
}

fn panel_state_to_leaf(state: &PanelState) -> LeafPanel {
    let map = match &state.info {
        PanelInfo::Panel(Value::Object(obj)) => Some(obj.clone()),
        _ => None,
    };
    LeafPanel::new(state.panel_name.clone(), map)
}
