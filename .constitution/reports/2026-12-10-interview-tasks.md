# Interview record — Stage 4 (Tasks), remaining P0 horizon (2026-12-10)

Target: Tasks (`planning-engineering-execution`), Evolution mode, with the operator's instruction to "be open to judge anything that could touch upstream". Revision: `92e8960` on `master`. Pass: Full (operator choice), with four read-only reconnaissance agents (Sonnet) and one external-grounding agent (Sonnet); no spikes were run and no design review was commissioned. Communication channel: this Claude Code CLI session. Every ruling below is the operator's answer in that session; none was deferred, so the open-decisions register gains no entry (OD-01 to OD-04 stay closed, and no `proposed` entries were pending).

## Starting state

- `tasks/epics/` is empty; twelve epics are archived (A, B, C, D, E, F, H, M, P, Q, R, T). `validate` at `92e8960`: 0 errors, 0 warnings, 70 info. Outstanding obligations: none.
- Delivered end to end at `92e8960`: CAP-001, 002, 003, 004, 031, 036, 044, 045; CAP-046 and 052 at contract level. Claimed by archived epics but built only in core, without UI: CAP-007, 018 to 022, 026, 030, 033, 048, 050, 051. Absent: CAP-009, 011, 023, 024, 025, 032, 037, 038, 039, 047, 059, 060, and almost all P1. `crates/gpui-admin-provider-supabase/src/lib.rs` is a 4-line stub; the facade `crates/gpui-admin/src/lib.rs` is 6 lines; `examples/showcase` depends on `gpui-admin-conformance` and runs on `MockProvider` and synthetic data.
- Stage 3 binds roughly half the remaining P0 work. No contract or ADR exists for drafts, the form input catalog (the built `FieldMachine` pattern is unrecorded), temporal rendering, the Shell/Follow/Edit Panel behavior, the first-party data Provider's mapping and pins, the S3 Object Store implementation and its client pin, the deep-link parser and recipe, the Adopter's application composition (facade) entry point, or onboarding verification. Several sidecar and stack rows are stale against the code, and routed items from reconciliation-3 to -5 are partly unapplied (listed under the Stage 3 handoff below).
- All 85 PRD records and all 20 architecture records are `assumed`: every archived closeout has `settled: []`.
- `INFO-CAL` reports 3.33. Re-measurement shows that figure is an artifact (see Calibration).
- The showcase Backend (`backends/showcase/init/showcase-backend.sql`) has three tables (organizations, users, tickets): no junction, no `numeric`, `date`, or naive time column, no file or image column, and almost no field-attributable constraints.
- `gpui-admin-core` declares `gpui` in its manifest but uses only `gpui_http_client` in code (checked by grep), so RSK-02's substrate-independence claim holds in practice.

## Rulings

| # | Question | Ruling | Operator reasoning or note |
| :--- | :--- | :--- | :--- |
| R1 | Interview depth | Full pass | — |
| R2 | Planning horizon | All remaining P0 (demo-complete). Stage 1 to 3 Evolution passes run before Stage 4 writes epics, so the whole graph is bound by real contracts. | — |
| R3 | What CAP-047 must prove | CI runs conformance against the compose stack; a release-time live probe runs the same suite against a real hosted backend. After R8 the hosted target is a hosted PostgreSQL instance. | — |
| R4 | Concurrency | 3 lanes | — |
| R5 | Release in horizon | No. The plan stops at demo-complete; release-plz, crates.io publishing, and release automation belong to a later release pass. | — |
| R6 | Ordering rule | UI breadth first: Operator UI epics lead on `MockProvider`; the real Provider and the showcase rewire land late. | Chosen over the recommended "real backend first". The risk (PostgREST/SQL mapping surprises reopening mock-only UI acceptance) was stated; R7 mitigates it. |
| R7 | Early Provider pilot | Yes: a thin first-party Provider pilot (read, window, filter, one update, error-to-Field mapping, conformance against compose) runs early in a parallel lane and blocks nothing. | — |
| R7b | Where the hosted-backend probe lives | Deferred with release. Stage 4 records it as a deferred ticket so it stays visible under Outstanding obligations, owned by the later release pass. | — |
| R8 | First-party Provider for v1 | Direct PostgreSQL (wire protocol). PostgREST becomes a later Provider or a community one (CAP-061). | Operator: "I actually don't remember us making PostgREST our main focus, we should support what makes sense, not a specific backend." Provenance check: "First verified Provider: Supabase/PostgREST" entered `prd/vision.md` in the v0.1.0 constitution (`a6f7792`, 2026-07-09), seeded from a pre-constitution draft, and no interview ever ruled on it. Rationale for PostgreSQL: it pairs with the catalog Schema Source, reuses the workspace's `postgres` and `tokio-postgres-rustls` rows (EPIC-T), covers any Postgres host (self-hosted, Supabase, Neon, RDS, Cloud SQL), maps Capabilities natively (exact count, keyset cursor, guarded conditional update, ILIKE or full-text search, SQLSTATE errors naming constraint and column), and is verified on compose Postgres alone. Accepted cost: Operators need network reach and credentials for the database; API-only Backend Owners wait for a later Provider. A generic REST/OpenAPI Provider was rejected as not honestly feasible (no standard filter, paging, conditional-update, or error-to-Field semantics). |
| R9 | Showcase Backend growth | Grow the one helpdesk domain: tags plus a `ticket_tags` junction, ticket attachments (image and file through MinIO), organization invoices (`numeric` amount, `date` due date, a local-time field), and CHECK constraints that produce field-attributable errors. The CLI equivalence snapshots re-baseline in the same epic. | — |
| R10 | P0 navigation | Promote the declaration-driven sidebar to P0 by splitting CAP-041; breadcrumbs stay P1. | — |
| R11 | Backend unreachable, slow, or wrong | P0 minimal: a connectivity indicator and degraded banner; Lists keep cached rows marked stale; mutations stay honestly pending or failed (already built). Automatic reconvergence after reconnect stays P1 (CAP-050). Needs a Stage 1 capability line and a Stage 3 connectivity state-machine contract (BND-06). | — |
| R12 | CAP-060 backend coverage | Superseded by R8: the 30-minute guide targets PostgreSQL schemas on any Postgres host. | — |
| R13 | CAP-060 verification | Agent walkthrough only: a fresh agent in a clean container follows `docs/` verbatim against a sample PostgreSQL stack (`live_probe`, steps and wall-clock in the evidence manifest). No human timed run is planned. | Chosen over the recommended agent-plus-human run. |
| R14 | Upstream certainty | Settle now and require it going forward. The Stage 1 and Stage 2 Evolution passes settle what the code proves, with repository evidence; Stage 4 names, per ticket, the upstream records its acceptance settles, so closeouts populate `settled`. | — |
| R15 | Calibration basis | Estimate against the re-measured ratio (about 1.03 at about 250 authored lines per point), citing this record; add 40 to 70 percent for single-ticket core API epics. Archived actuals stay untouched. The measurement defect is reported to the skills owner (below). | — |
| R16 | Dependency entry | Each epic owns the manifests of the crates it owns. | Chosen over the recommended per-wave dependency PR. |
| R16b | Shared dependency files | Root `Cargo.toml` `[workspace.dependencies]` and `Cargo.lock` are shared and merge-resolved: no epic owns them; an epic may append its Stage 3-pinned rows and let `Cargo.lock` regenerate; conflicts are resolved on rebase by re-running cargo, never by hand-merging the lock. Stage 3 records the rule in `guidelines.md`, replacing the "no later epic edits a manifest" sentence. | — |
| R17 | `#[path]` sharing of `drift.rs` | Fix in horizon: Stage 3 adds a small internal library crate (working name `gpui-admin-drift`) that `gpui-admin-macros` and `gpui-admin-cli` both depend on; Stage 4 plans a 1 to 2 point tooling ticket. Reason: `crates/gpui-admin-cli/src/cmd/check.rs:8` includes `../../../gpui-admin-macros/src/drift.rs`, which `cargo package` cannot include, a latent publish blocker. | — |
| R18 | Showcase ownership | Each UI epic verifies on its own `examples/<feature>/` binary against `MockProvider`, plus public-interface tests. A final Showcase epic (CAP-059) composes everything into `examples/showcase` against the PostgreSQL Provider and the grown compose schema, and runs the NFC meters. | — |
| R19 | CAP-048 proof | Two PostgreSQL bindings: compose gains a second database (working name `billing`); some Resources bind to the default Provider, others to a second PostgreSQL Provider instance with its own Snapshot namespace. Cross-Provider Relations stay P1 (CAP-034). | — |
| R20 | CAP-035 floating | Narrow P0 to split, tabs, side docks, and zoom, which the pinned substrate provides; floating moves to a P2 capability pending substrate support. Stage 3 drops or marks the lossy `Tiles` layout variant. | Grounded below (G1). |
| R21 | Linux windowing fix | Fast lane now, ahead of every UI epic: add `features = ["x11", "wayland"]` to the root `gpui_platform` row; verify by launching the tracer on Linux and seeing a mapped window. | Grounded below (G2). Consequence: GA-C002's Linux live evidence observed a headless run. |

Defaults stated back to the operator and not objected to:

- SPK-GA-C005's recommendations, routed to GA-D002 and absent from the code (only overscan exists), are in horizon as one performance-hardening ticket against NFC-01 and NFC-05: page-aligned demand (`PAGE_SIZE=128`, `OVERSCAN=32`), an LRU cap of 25,000 to 50,000 rows per `QueryEntry`, scrub debounce of 50 to 80 ms, and an in-flight cap of 4 to 8.
- SPK-GA-F006 follow-ups: the split `<app>-schema` crate advice for schemas above about 50 Resources goes into the onboarding docs; the build-time trend becomes a local benchmark in the Showcase epic, not a CI gate (owner policy keeps CI to behavior checks, and timing gates on shared runners are unreliable).
- Diagnostics (BND-14) stays out of the horizon; no P0 capability needs it.
- Stale legacy ids in code comments (`CAP-603/604`, `CAP-701/703`, "lands in Epic E", "lands in Epic G") are fixed by whichever epic touches those files.

## Calibration (R15)

Archived actuals were re-measured as merge-commit diffs excluding `**/Cargo.lock`, `**/*.snap`, and `.constitution/**`. Spot checks run in this session: `74c9b99` (EPIC-Q) 7 files, 1,705 lines against a recorded 9,671 and 119 files; `146baa2` (EPIC-H) 2 files, 1,096 lines against a recorded 9,092 and 114 files; `d9ee483` (EPIC-F) 16 files, 3,916 lines.

| Epic | Estimate | Recorded actual | Authored (re-measured) | Authored ratio |
| :--- | ---: | ---: | ---: | ---: |
| H | 750 | 9,092 | 1,096 | 1.46 |
| M | 2,500 | 11,550 | 3,538 | 1.42 |
| R | 2,000 | 11,393 | 3,397 | 1.70 |
| Q | 1,250 | 9,671 | 1,705 | 1.36 |
| B | 4,000 | 12,897 | 4,736 | 1.18 |
| T | 900 | 1,230 | 946 | 1.05 |
| C | 2,750 | 10,807 | 2,778 | 1.01 |
| D | 6,500 | 5,928 | 5,970 | 0.92 |
| F | 4,250 | 11,936 | 3,916 | 0.92 |
| E | 5,500 | 12,422 | 4,254 | 0.77 |
| P | 1,250 | 8,375 | about 194 | 0.16 |

Totals: about 32,500 authored lines against 31,650 estimated, about 1.03. Single-ticket core API epics (H, M, R, Q) ran 1.4 to 1.7. `review_rounds` is 0 for every epic, so it carries no friction signal.

### Finding for the skills owner (outside this repository)

The execute-epic closeout or `reconcile` actuals measurement is defective: diffs were taken against a stale base (`files_touched` of 114 to 142 against 3 to 17 in the real commits), `Cargo.lock` and `.snap` were counted despite `diff_exclusions`, `merged_commit` values are wrong (H, M, T all record `146baa2`; C, D, Q record `649638b`; B and E record `fa7c0eb`), all lines are attributed to the first ticket, and `review_rounds` is always 0. Fix the measurement to use each PR's merge commit against its first parent with `diff_exclusions` applied, attribute per ticket from milestone commits, and record real review rounds.

## Grounding (pinned sources)

Sources were read from the local cargo registry after `cargo fetch --locked` (tracked files unchanged), path prefix `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`, checked 2026-12-10. G1 and G2 were re-checked in this session by grep.

- **G1, dock capabilities, `gpui-component` 0.13.0 over `gpui-base` 0.13.0.** The dock layout engine lives in `gpui-base-0.13.0/src/dock/`; `gpui-component-0.13.0/src/dock/mod.rs` is a skin over it. Layout is a `PaneTree` of `Split` and `Tabs`, plus left, right, and bottom docks (`state.rs`, `DockPlacement`) and zoom (`dock_area.rs`, `set_zoomed_in`). Split: `DockArea::split_at`, `DockLayout::h_split`/`v_split`. Tabs: `add_panel`, `move_panel`, `PaneTree::set_active`. Floating or tiles: absent (no `float` or `tiles` match in either dock tree). Persistence: `DockArea::dump` to `DockAreaState`, `DockArea::load`, `register_panel` and `PanelRegistry`, placeholder for unknown panels, `DockEvent::LayoutChanged`. Find and activate: `select_panel(PanelId)`, `DockArea::panel(id)`, `PaneTree::panels()`, `find_panel_node()`; no lookup by Record key, so the app keeps a `RecordKey -> PanelId` map; whether `select_panel` moves keyboard focus is unverified. Panel-to-panel: no dock bus (`PanelEvent` is `ZoomIn`, `ZoomOut`, `LayoutChanged`); Follow uses ordinary GPUI entity `subscribe`/`observe`. Repo: `crates/gpui-admin-ui/src/shell/panel.rs` maps the repo's `PanelNode::Tiles` to a plain tab group, dropping geometry.
- **G2, Linux windowing, `gpui-pre-platform` 0.3.16.** `Cargo.toml` features: `default = ["multithreaded"]`, `x11 = ["gpui_linux/x11"]`, `wayland = ["gpui_linux/wayland"]`; the Linux target dependency `gpui_linux` (package `gpui-pre-linux` =0.3.16) has `default-features = false`. The repo's root row `gpui_platform = { package = "gpui-pre-platform", version = "=0.3.16" }` enables neither, so no X11 or Wayland backend compiles and the application starts headless (`gpui-pre-linux-0.3.16/src/linux.rs`). Features on `gpui-pre` itself do not forward to `gpui-pre-linux`. Confirms `spikes/SPK-GA-C005.md` discovered constraint 4. The fix (R21) was derived from the feature graph, not yet built.

## Realignment order and stage handoffs

Stage 4 cannot write the epic graph until the upstream passes below land, because it is forbidden to invent contracts. Order:

1. **Fast lane (code):** R21, the Linux `x11`/`wayland` features, with `Constitution-Lane: fast` trailers.
2. **Stage 1 Evolution (`prd/`):** `vision.md` first-party Provider line to direct PostgreSQL with protocol-level Provider framing (R8); CAP-047 wording (R3, R7b); split CAP-041 into a P0 sidebar and P1 breadcrumbs (R10); a new P0 capability for the connectivity indicator and degraded banner (R11); narrow CAP-035 and add a P2 floating capability (R20); CAP-060 wording for PostgreSQL schemas and agent-walkthrough proof (R12, R13); settle delivered capabilities with repository evidence after checking each against its tests (R14; candidates CAP-001, 002, 003, 004, 031, 036, 044, 045); glossary check for any new term the connectivity capability introduces.
3. **Stage 2 Evolution (`architecture/`):** BND-06 connectivity state machine for the P0 banner and a Provider Gateway framing that no longer implies HTTP transport (R8, R11); update flow-provider-contract-and-capabilities, flow-adopter-onboarding, and flow-windowed-browsing for R8, R18, R19, R20; settle built boundaries with repository evidence and replace the stale "Not yet mapped to a code path" assumptions (R14; candidates BND-01 to 05 and 08, BND-09 in part); RSK-02 text still describes dual-location git revs while the code is registry-resolved. Not ruled here and for Stage 2 to raise with the operator: whether the code's split of `DataError` and `MutationError` is the intended error taxonomy (the flow describes one).
4. **Stage 3 Evolution (`tech-spec/`), preceded by `/interview for TechSpec`** so the ADR-level choices get two independent designs: the first-party PostgreSQL Provider ADR (client runtime model, pooling, TLS reuse, SQLSTATE-to-Field mapping, Capability mapping, credential intake without plaintext persistence under NFC-32, ADR-003's applicability to non-HTTP Providers, superseding ADR-008's Provider framing, crate rename from `gpui-admin-provider-supabase`); temporal rendering (whether ICU4X is needed); the S3 Object Store client; Drafts storage (BND-15). Also: contracts for the form input catalog (record `FieldMachine`), Shell, Follow, and Edit Panel focus (the `RecordKey -> PanelId` map), the deep-link parser and its recipe, application composition through the facade, and the connectivity state machine; the `gpui-admin-drift` crate in the layout (R17); the showcase data model growth and second database (R9, R19); the `Tiles` layout variant (R20); `guidelines.md` rules for R16 and R16b, the `examples/<feature>/` convention (R18), live recipes for per-feature example windows, PostgreSQL conformance on compose, and the agent onboarding walkthrough (R13), and the `docs/` layout. Alignment items: stale rows (compose, PostgreSQL, PostgREST, and MinIO pins that say compose does not exist; the `cli` sidecar and `cli.md:50` saying scaffold and check are unbuilt; `replica-entry` saying `entry.rs` is absent; the `tracer-window` exists-flag contradiction between front matter and prose; "planned shape" prose in `object_store.md` and `resource_builder.md`); unapplied reconciliation patterns (the dedicated `gpui-admin-http` thread, `DataError::Transport` retry classification, rustls provider installation and header/URI redaction, the undo-window logical clock, `FieldMachine` and `FormSubmitError`, the `FieldValue`/`FilterValue` mapping, `DEFAULT_PROVIDER_BINDING`, `ErasedField` relation verification, the Linux CI lane's no-`SKIPPED` rule, `QueryEntry` range spans, the per-id overlay map, the `RecordSlot` shape, the boot-assertion contract); settle sidecars the evidence now supports.
5. **Stage 4 (`tasks/`):** the epic graph for all remaining P0 under R4 to R7, R9, R13, R15 to R19 and the stated defaults: UI epics first on `MockProvider` with per-feature examples; the PostgreSQL Provider pilot in a parallel lane early; the full Provider and showcase rewire late; a final Showcase epic (CAP-059, NFC meters, two PostgreSQL bindings); onboarding docs with the agent walkthrough (CAP-060); the `drift.rs` crate extraction ticket; the C005 performance-hardening ticket; a deferred ticket for the release-time hosted PostgreSQL conformance probe (R7b); each ticket naming the upstream records it settles (R14). Concurrency block unchanged: one worktree per epic, `type/description` branches, squash merge.

## Authority and stop boundary

The operator invoked `/interview` for Stage 4. This record grants no authority to run the stage passes, the fast-lane fix, or commits; the interviewer asks once before continuing.

## Addendum — dependency refresh and fast-lane results (same session)

After the interview the operator added, verbatim: "we're going to take this moment as well to bump all dependencies that make sense. Like, we can upgrade them. I don't have any reasons for not to, unless it makes it so that people using older runtimes or similar may have issues. So I'm going to leave that for your own judgment."

Decisions taken under that delegation, each independently reviewed:

- **D1, devenv inputs refreshed** (`devenv update`, nixpkgs 2026-07 to 2026-12). The old shell's glibc 2.42 could not load the host's Mesa Vulkan drivers (`GLIBC_2.44`), so GPUI found no GPU adapter inside the shell.
- **D2, semver-compatible lock refresh, plus `dirs` 6 to 7.** No package declares a `rust-version` above the workspace MSRV 1.100.0, which is also the current stable toolchain, so Adopters need nothing newer. The `dirs` 7 break touches only `preference_dir` on Windows; the layout store uses `config_dir`.
- **D3, `notify-rust` held at 4.18.2.** 4.19.0 pulls a second, heavy `zbus` (6.x) beside the 5.x that `ashpd` needs.
- **D4, `syn` 3 and `prettyplease` 0.3 deferred to planned work.** `syn` 3 is already compiled transitively, so moving costs no build time, but it means migrating the derivation macros, the drift engine, and the scaffold emitter. Stage 4 plans that migration together with the R17 `drift.rs` crate extraction, since both touch the same files.
- **D5, the GPUI substrate family is unchanged.** `gpui-pre` 0.3.16 and `gpui-component` 0.13.0 are the latest releases (checked with `cargo search` on 2026-12-10), so R20's grounding stands.

Fast-lane results: PR #25 (`chore/dependency-refresh`: code commit plus a tech-spec pin-alignment commit, tech-spec v0.4.5 and v0.4.6) and PR #26 (`fix/linux-windowing-features`, R21: code commit plus a tech-spec note commit, v0.4.7), stacked, each to be merged with a rebase merge so the `Constitution-Lane: fast` trailer survives and code and specification stay in separate commits. R21 was verified on Linux (Hyprland, AMD RADV): the tracer maps a native Wayland window and, with `WAYLAND_DISPLAY` unset, an X11 window through XWayland; the relaunch logs `restored_from_disk=true`. The tracer window reports an empty title and window class; the Shell epic should set both.
