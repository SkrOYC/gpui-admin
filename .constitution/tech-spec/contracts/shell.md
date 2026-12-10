# Workspace Shell — pinned behavior

Companion to `shell.meta.yaml`. Logical source: BND-11 and `flow-windowed-browsing` (chapters "Master-detail follow and edit protection", "Workspace arrangement and restoration", and "Degraded connectivity and recovery"). Substrate facts are the G1 grounding in `reports/2026-12-10-interview-tasks.md`: the dock engine lives in `gpui-base` 0.13.0 and `gpui-component` 0.13.0 skins it.

## Arrangement (CAP-035)

- P0 arrangement is what the substrate provides: splits (`DockArea::split_at`, `DockLayout::h_split` and `v_split`), tab groups (`add_panel`, `move_panel`, `PaneTree::set_active`), left, right, and bottom edge docks (`DockPlacement`), and zoom for temporary maximize (`set_zoomed_in`). Free floating is P2 (CAP-062); the substrate has none.
- Zoom is transient and is not persisted. Splits, tabs, and edge docks persist through the layout store (`data-models/workspace-layout.md`, format 2).

## Panels

- Panel kinds are `list:<key>`, `show:<key>`, `edit:<key>`, and `create:<key>` (ADR-016). Leaf state carries the canonical Record id for show and edit, the query for list, and the create slot for create (which reconnects a restored create panel to its Draft).
- Unknown kinds restore as inert placeholders (RSK-08), as built.

## Follow (CAP-037)

- Follow is ordinary GPUI entity observation: a Show panel opened from a List subscribes to that List panel's selection entity (`cx.subscribe` or `cx.observe`). The substrate has no dock event bus; `PanelEvent` carries only zoom and layout changes.
- Closing the source drops the subscription; the follower freezes on its last Record and becomes an ordinary panel.
- Follow is browse-only: Edit and Create panels never subscribe to a selection.

## Edit focus (CAP-038)

- The Shell keeps a map from `RecordKey` (Provider Binding, `Resource::KEY`, canonical id serialized through serde; `Resource::Id: Serialize + DeserializeOwned`, X1) to the `PanelId` of the open Edit panel, because the substrate has no lookup by Record.
- Opening Edit for a key in the map selects that panel (`select_panel`) and explicitly moves keyboard focus to it; whether `select_panel` alone moves focus is unverified, so the Shell does not rely on it. Otherwise it mounts a new Edit panel and inserts the key. Closing the panel removes the key.
- The same key is the Draft lease key, so one live Edit panel writes a given Draft (ADR-015).

## Window

- One OS window per Workspace. The window sets `app_id` and title from the composition `AppIdentity` (ADR-016); the tracer's empty title and window class are fixed this way.

## Sidebar (CAP-041)

- Declaration-driven: sections and typed entries from the composition builder; Resources not placed in a section appear in a default section. Activating an entry opens that Resource's List panel.

## Connectivity indicator (CAP-064)

- The Shell observes each binding's connectivity state (`connectivity.md`) and shows a persistent, non-modal indicator per Backend while it is not `Healthy`; only Panels bound to that binding are marked stale.
