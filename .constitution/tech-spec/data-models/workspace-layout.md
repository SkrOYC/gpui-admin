# Workspace Layout Store — companion notes (R9)

**Artifact:** `crates/gpui-admin-ui/workspace-layout.schema.json` (JSON Schema 2020-12). The persisted types in `crates/gpui-admin-ui/src/state_store.rs` generate their schema through `schemars` (`LayoutStore::generated_schema`), and the `shell::roundtrip` tests check saved files against the committed schema. GA-C004 built the store (EPIC-C).

## Purpose & location

Per-machine persistence of Workspace arrangements (CAP-036, NFC-22). Lives in the platform config directory (`dirs` 7, `dirs::config_dir()`): one index file `<config_dir>/<app>/workspaces.json` conforming to this schema. Saves are atomic (write a temporary file, `sync_all`, rename).

## Invariants

1. **No credentials and no Backend data — by type.** The persisted structs cannot represent secrets or Records. Stored payloads: Workspace and panel state, and, as they land, Operator preferences, per-Resource column masks and sort overrides, and Saved Query bookmarks. Drafts are not stored here: each Draft is its own file under the local data directory (ADR-015, `drafts.md`).
2. **Total restoration (RSK-08):** unknown `format_version` or unresolvable `panel_kind` restores as an inert placeholder panel naming what it referenced; a column mask over a vanished Field degrades the same way. Restoration never crashes and never drops the arrangement.
3. **Deep Links never pass through this store as links** — shared addressing carries content identity only; layouts, masks, and bookmarks are personal (CAP-039 boundary). Bookmarks store parsed queries, not raw link strings.
4. Crash exits restore the last persisted state (debounce window is the accepted loss bound); Drafts tighten that bound for form input specifically (CAP-025).

## `Tiles` variant (deprecated, R20)

`PanelNode::Tiles` (positioned floating tiles) is lossy: the pinned substrate has no floating panels, so the loader restores a tiles node as a plain tab group and drops its bounds and z-order (`crates/gpui-admin-ui/src/shell/panel.rs`). Free floating is the P2 CAP-062. Decision (2026-12-10): `Tiles` is deprecated. Format 1 still reads it, lossily, so existing files restore; nothing writes it; format 2 removes it, and the format 1 to 2 migration turns every tiles node into a tabs node with the same leaf panels in order.

## Format 2 (decided 2026-12-10, CAP-035)

Not built. Format 1 persists only the center panel tree. CAP-035 at P0 is split, tabs, edge docks, and maximize over the substrate dock (`contracts/shell.md`), so format 2:

- adds per-Workspace edge docks: optional `left`, `right`, and `bottom`, each with an open flag, a size, and a panel tree;
- removes `Tiles` as above;
- persists no zoom state, because maximize is temporary.

`format_version` becomes 2; format 1 files migrate in the loader (no docks, tiles to tabs) and are backed up first.

## Migration notes

`format_version` bump + in-loader migration function per version step. Migrations transform old envelopes to current; on any migration failure, fall back to placeholder-panel restoration of whatever subtree survives. Old files are backed up alongside (`.bak-vN`) before rewrite.
