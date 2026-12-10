//! Local State Store (R9): schema-conformant, atomic persistence for
//! workspace layouts (`crates/gpui-admin-ui/workspace-layout.schema.json`).
//!
//! Invariants:
//! - No credentials and no wholesale backend records by type construction.
//! - Atomic saves via write-to-temp-file + flush/sync + rename.
//! - Total restoration (RSK-08): unknown `format_version` or unparseable
//!   subtrees degrade to inert placeholder panels rather than crashing or
//!   dropping the workspace arrangement.

use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use schemars::{JsonSchema, Schema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Current persisted layout envelope version.
pub const CURRENT_FORMAT_VERSION: u32 = 1;

/// Panel kind identifier for an inert placeholder panel (RSK-08).
pub const PLACEHOLDER_PANEL_KIND: &str = "placeholder";

/// Errors produced by [`LayoutStore`] I/O or serialization.
#[derive(Debug)]
pub enum StateStoreError {
    /// Platform config directory could not be determined.
    NoConfigDir,
    /// Filesystem I/O failure.
    Io(std::io::Error),
    /// JSON serialization failure.
    Serialize(serde_json::Error),
}

impl std::fmt::Display for StateStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoConfigDir => f.write_str("could not determine platform config directory"),
            Self::Io(err) => write!(f, "layout store I/O error: {err}"),
            Self::Serialize(err) => write!(f, "layout store serialization error: {err}"),
        }
    }
}

impl std::error::Error for StateStoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoConfigDir => None,
            Self::Io(err) => Some(err),
            Self::Serialize(err) => Some(err),
        }
    }
}

impl From<std::io::Error> for StateStoreError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<serde_json::Error> for StateStoreError {
    fn from(err: serde_json::Error) -> Self {
        Self::Serialize(err)
    }
}

/// Root persistence envelope conforming to `workspace-layout.schema.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceLayoutFile {
    /// Envelope version (`>= 1`).
    pub format_version: u32,
    /// Workspace id focused at last exit.
    #[serde(default)]
    pub active_workspace: Option<String>,
    /// Persisted workspace arrangements.
    pub workspaces: Vec<Workspace>,
}

impl WorkspaceLayoutFile {
    /// Creates a new layout file at [`CURRENT_FORMAT_VERSION`].
    pub fn new(workspaces: Vec<Workspace>, active_workspace: Option<String>) -> Self {
        Self {
            format_version: CURRENT_FORMAT_VERSION,
            active_workspace,
            workspaces,
        }
    }
}

/// One persisted workspace window and its panel tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    /// Stable workspace identity.
    pub id: String,
    /// Optional operator-assigned workspace name.
    #[serde(default)]
    pub name: Option<String>,
    /// Optional saved window geometry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowGeometry>,
    /// Root node of the panel tree.
    pub root: PanelNode,
}

/// Saved OS window bounds and display identifier.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowGeometry {
    /// Window X coordinate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    /// Window Y coordinate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// Window width in logical pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// Window height in logical pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// Optional display identifier.
    #[serde(default)]
    pub display: Option<String>,
}

/// Split orientation for [`SplitNode`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SplitAxis {
    /// Side-by-side horizontal split.
    Horizontal,
    /// Top-to-bottom vertical split.
    Vertical,
}

/// Panel tree node: split, tab group, floating tiles, or leaf panel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PanelNode {
    /// Split container dividing space along `axis`.
    Split(SplitNode),
    /// Tabbed container of leaf panels.
    Tabs(TabsNode),
    /// Floating tile container.
    Tiles(TilesNode),
    /// Single leaf panel.
    Panel(LeafPanelBody),
}

impl PanelNode {
    /// Convenience constructor for a horizontal split.
    pub fn horizontal_split(children: Vec<Self>, sizes: Vec<f64>) -> Self {
        Self::Split(SplitNode {
            axis: SplitAxis::Horizontal,
            sizes,
            children,
        })
    }

    /// Convenience constructor for a vertical split.
    pub fn vertical_split(children: Vec<Self>, sizes: Vec<f64>) -> Self {
        Self::Split(SplitNode {
            axis: SplitAxis::Vertical,
            sizes,
            children,
        })
    }

    /// Convenience constructor for a leaf panel node.
    pub fn leaf(panel_kind: impl Into<String>, state: Option<Map<String, Value>>) -> Self {
        Self::Panel(LeafPanelBody {
            panel_kind: panel_kind.into(),
            state,
        })
    }

    /// Convenience constructor for a tabs container.
    pub fn tabs(children: Vec<LeafPanel>, active_index: Option<usize>) -> Self {
        Self::Tabs(TabsNode {
            active_index,
            children,
        })
    }
}

/// Split container body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SplitNode {
    /// Split orientation.
    pub axis: SplitAxis,
    /// Optional per-child sizes in logical pixels.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sizes: Vec<f64>,
    /// Child panel nodes (non-empty).
    pub children: Vec<PanelNode>,
}

/// Tabbed container body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TabsNode {
    /// Zero-based active tab index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_index: Option<usize>,
    /// Leaf panels hosted as tabs.
    pub children: Vec<LeafPanel>,
}

/// Floating tiles container body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TilesNode {
    /// Positioned floating tiles.
    pub children: Vec<TileItem>,
}

/// One positioned floating tile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TileItem {
    /// Leaf panel hosted inside the tile.
    pub panel: LeafPanel,
    /// Tile position and size.
    pub bounds: TileBounds,
    /// Optional stacking z-index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z_index: Option<i64>,
}

/// Bounding rectangle for a floating tile.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TileBounds {
    /// X coordinate.
    pub x: f64,
    /// Y coordinate.
    pub y: f64,
    /// Width in logical pixels.
    pub width: f64,
    /// Height in logical pixels.
    pub height: f64,
}

/// Discriminator constant `"panel"` for standalone [`LeafPanel`] values inside
/// [`TabsNode`] and [`TilesNode`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LeafPanelTag {
    /// Always serializes as `"panel"`.
    #[default]
    Panel,
}

/// Leaf panel payload (without the outer `"kind"` tag, used by `PanelNode::Panel`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeafPanelBody {
    /// Registry-resolved panel kind string (e.g. `"list:users"`, `"edit:users"`).
    pub panel_kind: String,
    /// Optional panel-kind-owned state object (must not contain record data or credentials).
    #[serde(default)]
    pub state: Option<Map<String, Value>>,
}

/// Standalone leaf panel carrying `"kind": "panel"` for [`TabsNode`] and [`TilesNode`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeafPanel {
    /// Discriminator tag (`"panel"`).
    pub kind: LeafPanelTag,
    /// Registry-resolved panel kind string.
    pub panel_kind: String,
    /// Optional panel-kind-owned state object.
    #[serde(default)]
    pub state: Option<Map<String, Value>>,
}

impl LeafPanel {
    /// Creates a new leaf panel entry.
    pub fn new(panel_kind: impl Into<String>, state: Option<Map<String, Value>>) -> Self {
        Self {
            kind: LeafPanelTag::Panel,
            panel_kind: panel_kind.into(),
            state,
        }
    }

    /// Converts into [`LeafPanelBody`].
    pub fn into_body(self) -> LeafPanelBody {
        LeafPanelBody {
            panel_kind: self.panel_kind,
            state: self.state,
        }
    }

    /// Builds a [`LeafPanel`] from a [`LeafPanelBody`].
    pub fn from_body(body: LeafPanelBody) -> Self {
        Self {
            kind: LeafPanelTag::Panel,
            panel_kind: body.panel_kind,
            state: body.state,
        }
    }
}

/// Result of loading a persisted layout file under the total-restoration rule.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadOutcome {
    /// Parsed cleanly at [`CURRENT_FORMAT_VERSION`].
    Current(WorkspaceLayoutFile),
    /// Degraded restoration (unknown `format_version` or unparseable payload):
    /// returns a valid placeholder layout and human-readable warnings instead
    /// of crashing.
    Degraded {
        /// Safe fallback layout with placeholder panels.
        layout: WorkspaceLayoutFile,
        /// Diagnostic warnings describing why degradation occurred.
        warnings: Vec<String>,
    },
}

impl LoadOutcome {
    /// Returns the restored [`WorkspaceLayoutFile`] regardless of whether it
    /// was current or degraded.
    pub fn into_layout(self) -> WorkspaceLayoutFile {
        match self {
            Self::Current(layout) | Self::Degraded { layout, .. } => layout,
        }
    }
}

/// Atomic R9 layout store backed by a single JSON file on disk.
#[derive(Clone, Debug)]
pub struct LayoutStore {
    path: PathBuf,
}

impl LayoutStore {
    /// Creates a layout store pointing at `path`.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Resolves the default platform config path (`<config_dir>/<app_name>/workspaces.json`).
    pub fn default_path(app_name: &str) -> Result<PathBuf, StateStoreError> {
        let base = dirs::config_dir().ok_or(StateStoreError::NoConfigDir)?;
        Ok(base.join(app_name).join("workspaces.json"))
    }

    /// Returns the file path managed by this store.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Generates the JSON Schema (2020-12) directly from the persisted Rust types.
    pub fn generated_schema() -> Schema {
        schema_for!(WorkspaceLayoutFile)
    }

    /// Atomically persists `layout` using write-to-temp + fsync + rename.
    pub fn save(&self, layout: &WorkspaceLayoutFile) -> Result<(), StateStoreError> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let payload = serde_json::to_vec_pretty(layout)?;
        let tmp_path = temp_path_for(&self.path);
        {
            let mut file = File::create(&tmp_path)?;
            file.write_all(&payload)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
        }
        fs::rename(&tmp_path, &self.path)?;
        Ok(())
    }

    /// Loads the persisted layout if present.
    ///
    /// Returns `Ok(None)` when no file exists yet. Never fails on unknown
    /// `format_version` or malformed envelopes; instead returns
    /// [`LoadOutcome::Degraded`] with placeholder panels (RSK-08).
    pub fn load(&self) -> Result<Option<LoadOutcome>, StateStoreError> {
        if !self.path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&self.path)?;
        Ok(Some(self.parse_total(&raw)))
    }

    fn parse_total(&self, raw: &str) -> LoadOutcome {
        let parsed_value: Value = match serde_json::from_str(raw) {
            Ok(val) => val,
            Err(err) => {
                let reason = format!("unparseable workspace layout JSON: {err}");
                return LoadOutcome::Degraded {
                    layout: placeholder_layout("main", PLACEHOLDER_PANEL_KIND, &reason),
                    warnings: vec![reason],
                };
            }
        };

        let version = parsed_value
            .get("format_version")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());

        match version {
            Some(CURRENT_FORMAT_VERSION) => match serde_json::from_value(parsed_value) {
                Ok(layout) => LoadOutcome::Current(layout),
                Err(err) => {
                    let reason = format!(
                        "layout file v{CURRENT_FORMAT_VERSION} failed schema decode: {err}"
                    );
                    LoadOutcome::Degraded {
                        layout: placeholder_layout("main", PLACEHOLDER_PANEL_KIND, &reason),
                        warnings: vec![reason],
                    }
                }
            },
            Some(other) => {
                self.backup_unknown_version(other, raw);
                let reason = format!(
                    "unsupported layout format_version {other} (expected {CURRENT_FORMAT_VERSION})"
                );
                LoadOutcome::Degraded {
                    layout: placeholder_layout("main", PLACEHOLDER_PANEL_KIND, &reason),
                    warnings: vec![reason],
                }
            }
            None => {
                let reason = "layout file missing valid integer format_version".to_owned();
                LoadOutcome::Degraded {
                    layout: placeholder_layout("main", PLACEHOLDER_PANEL_KIND, &reason),
                    warnings: vec![reason],
                }
            }
        }
    }

    fn backup_unknown_version(&self, version: u32, raw: &str) {
        let mut backup = self.path.as_os_str().to_os_string();
        backup.push(format!(".bak-v{version}"));
        let backup_path = PathBuf::from(backup);
        if !backup_path.exists() {
            let _ = fs::write(backup_path, raw);
        }
    }
}

fn temp_path_for(target: &Path) -> PathBuf {
    let pid = std::process::id();
    let mut name = target.as_os_str().to_os_string();
    name.push(format!(".tmp.{pid}"));
    PathBuf::from(name)
}

fn placeholder_layout(workspace_id: &str, kind: &str, reason: &str) -> WorkspaceLayoutFile {
    let mut state = Map::new();
    state.insert("original_kind".to_owned(), Value::String(kind.to_owned()));
    state.insert("reason".to_owned(), Value::String(reason.to_owned()));

    WorkspaceLayoutFile::new(
        vec![Workspace {
            id: workspace_id.to_owned(),
            name: Some("Restored (degraded)".to_owned()),
            window: None,
            root: PanelNode::leaf(PLACEHOLDER_PANEL_KIND, Some(state)),
        }],
        Some(workspace_id.to_owned()),
    )
}
