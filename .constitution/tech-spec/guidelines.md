---
verification_commands:
  - name: format
    label: "fmt check (ci.yml fmt job, devenv ci script)"
    command: cargo fmt --all -- --check
    exists: true
  - name: lint
    label: "clippy deny warnings, locked (ci.yml, devenv ci script)"
    command: cargo clippy --workspace --all-targets --locked -- -D warnings
    exists: true
  - name: build
    label: "workspace build, locked (ci.yml, devenv ci script)"
    command: cargo build --workspace --locked
    exists: true
  - name: test
    label: "workspace tests, locked (ci.yml, devenv ci script)"
    command: cargo test --workspace --locked
    exists: true
  - name: other
    label: GA-A001 workspace build and clippy
    command: "cargo build --workspace && cargo clippy --workspace --all-targets -- -D warnings"
    exists: true
  - name: other
    label: GA-A002 package file list
    command: cargo package -p gpui-admin-core --list --allow-dirty
    exists: true
  - name: other
    label: GA-A003 watch the CI run
    command: gh run watch --exit-status
    exists: true
  - name: other
    label: GA-A004 publish dry run
    command: cargo publish -p <crate> --dry-run
    exists: true
  - name: other
    label: GA-A005 repository visibility and branch protection
    command: "gh repo view --json visibility,defaultBranchRef && gh api repos/{owner}/{repo}/branches/master/protection"
    exists: true
  - name: other
    label: "workspace build then test, unlocked (local convenience; CI and GA-P001 use the locked rows above)"
    command: "cargo build --workspace && cargo test --workspace"
    exists: true
  - name: test
    label: GA-B provider tests
    command: "cargo test -p gpui-admin-core provider::"
    exists: true
  - name: test
    label: GA-B error taxonomy tests
    command: "cargo test -p gpui-admin-core error::"
    exists: true
  - name: docs
    label: GA-B provider tests and rustdoc
    command: "cargo test -p gpui-admin-core provider:: && cargo doc -p gpui-admin-core --no-deps"
    exists: true
  - name: test
    label: GA-H001 HttpClient adapter tests
    command: "cargo test -p gpui-admin-core http::"
    exists: true
  - name: test
    label: GA-B conformance suite
    command: cargo test -p gpui-admin-conformance
    exists: true
  - name: test
    label: GA-B mock provider passes conformance
    command: cargo test -p gpui-admin-conformance mock_passes_conformance
    exists: true
  - name: test
    label: GA-M001 minimal replica
    command: "cargo test -p gpui-admin-core replica::minimal"
    exists: true
  - name: test
    label: GA-C002 list binding
    command: "cargo test -p gpui-admin-ui list::"
    exists: true
  - name: test
    label: GA-M002 minimal mutation and form
    command: "cargo test -p gpui-admin-core mutation::minimal && cargo test -p gpui-admin-ui form::"
    exists: true
  - name: test
    label: GA-C dock round-trip
    command: "cargo test -p gpui-admin-ui shell::roundtrip"
    exists: true
  - name: other
    label: GA-C005 spike report exists
    command: test -s .constitution/spikes/SPK-GA-C005.md
    exists: true
  - name: test
    label: GA-D replica store
    command: "cargo test -p gpui-admin-core replica::store"
    exists: true
  - name: test
    label: GA-D query entry
    command: "cargo test -p gpui-admin-core replica::entry"
    exists: true
  - name: test
    label: GA-D mutation lifecycle
    command: "cargo test -p gpui-admin-core mutation::"
    exists: true
  - name: test
    label: GA-D invalidation
    command: "cargo test -p gpui-admin-core replica::invalidation"
    exists: true
  - name: test
    label: GA-D freshness
    command: "cargo test -p gpui-admin-core replica::freshness"
    exists: true
  - name: test
    label: GA-D change feed
    command: "cargo test -p gpui-admin-core replica::feed"
    exists: true
  - name: test
    label: GA-D interleavings
    command: cargo test -p gpui-admin-core --test interleavings
    exists: true
  - name: test
    label: GA-E001 snapshot goldens
    command: cargo insta test -p gpui-admin-cli snapshot
    exists: true
  - name: test
    label: GA-E002 CLI command tree
    command: "cargo test -p gpui-admin-cli cli::tree"
    exists: true
  - name: probe
    label: GA-E003 showcase up and seeded read
    command: "cargo run -p gpui-admin-cli -- showcase up && curl -sf localhost:3000/users?limit=1"
    exists: true
  - name: test
    label: GA-E004 postgres introspect
    command: "cargo test -p gpui-admin-cli introspect::postgres"
    exists: true
  - name: test
    label: GA-E005 OpenAPI introspect
    command: "cargo test -p gpui-admin-cli introspect::openapi"
    exists: true
  - name: test
    label: GA-E frontend equivalence
    command: cargo test -p gpui-admin-cli --test equivalence
    exists: true
  - name: docs
    label: GA-R001 builder tests and rustdoc
    command: "cargo test -p gpui-admin-core resource:: && cargo doc -p gpui-admin-core --no-deps"
    exists: true
  - name: test
    label: GA-F002 derivation
    command: "cargo test -p gpui-admin-macros && cargo test -p gpui-admin-core derived::"
    exists: true
  - name: test
    label: GA-F003 drift UI test
    command: cargo test -p gpui-admin-macros --test ui
    exists: true
  - name: test
    label: GA-Q001 scaffolder goldens
    command: "cargo insta test -p gpui-admin-cli scaffold && cargo test -p gpui-admin-cli --test scaffold_compiles"
    exists: true
  - name: test
    label: GA-F005 check command
    command: "cargo test -p gpui-admin-cli cmd::check"
    exists: true
  - name: other
    label: GA-F006 spike report exists
    command: test -s .constitution/spikes/SPK-GA-F006.md
    exists: true
  - name: test
    label: GA-F007 boot assertions
    command: "cargo test -p gpui-admin-core registry::assert"
    exists: true
layout:
  - path: Cargo.toml
    purpose: "Workspace root: members, [workspace.dependencies] (EPIC-P adds the uuid, time, and rust_decimal baseline), [workspace.lints], shared metadata."
  - path: Cargo.lock
    purpose: Committed lockfile. Compatibility Policy section 2 and hermetic builds.
  - path: rust-toolchain.toml
    purpose: "Rust 1.100.0 plus rustfmt, clippy, and rust-analyzer. Source of truth for non-Nix contributors."
  - path: LICENSE-MIT
    purpose: MIT license text. Apache-2.0 was removed in v0.1.1.
  - path: README.md
    purpose: "Identity, quickstart, and the pre-1.0 breaking-change policy."
  - path: crates
    purpose: Workspace member crates.
  - path: crates/gpui-admin
    purpose: "Facade: prelude re-exports of core, ui, and macros. What Adopters cargo add."
  - path: crates/gpui-admin-core
    purpose: "R1 Provider Gateway, R2 Replica, R3 Mutation Coordinator."
  - path: crates/gpui-admin-core/src
    purpose: Core library sources.
  - path: crates/gpui-admin-core/src/provider
    purpose: "Contract traits, error taxonomy, capabilities, and the reqwest HttpClient adapter on its own tokio thread. Module root is mod.rs (tech-spec/contracts/provider.md). Object Store port is object_store.rs (tech-spec/contracts/object_store.md)."
  - path: crates/gpui-admin-core/src/replica
    purpose: "Record store, query entries, overlay, and invalidation."
  - path: crates/gpui-admin-core/src/mutation
    purpose: "Staged changes, undo window, per-Record FIFO, and settlement (R3)."
  - path: crates/gpui-admin-core/src/registry
    purpose: "R4 airlocks, warmth, and boot assertions. Deep-link grammar (tech-spec/contracts/deep_link.md) is implemented here. Epic G is deferred and has no ticket."
  - path: crates/gpui-admin-core/src/resource
    purpose: "Typed builder authoring surface. Planned module root is mod.rs; the shape is tech-spec/contracts/resource_builder.md."
  - path: crates/gpui-admin-core/src/session
    purpose: R7 auth surface and none-mode.
    exists: false
  - path: crates/gpui-admin-core/src/diag
    purpose: R8 introspection traits and tracing helpers.
    exists: false
  - path: crates/gpui-admin-core/tests
    purpose: "Headless gpui::test state-machine suites."
  - path: crates/gpui-admin-macros
    purpose: B4 derivation proc-macros. They consume the committed schema.rs.
  - path: crates/gpui-admin-cli
    purpose: B1 and B3. Binary name gpui-admin (ADR-007).
  - path: crates/gpui-admin-cli/src
    purpose: "CLI sources: introspect, snapshot, and scaffold."
  - path: crates/gpui-admin-cli/src/introspect
    purpose: postgres catalog frontend and openapi document frontend.
  - path: crates/gpui-admin-cli/src/snapshot
    purpose: Neutral schema.rs emission. emit.rs writes the format-2 exemplar kept in tech-spec/data-models/schema-snapshot.md.
  - path: crates/gpui-admin-cli/src/scaffold
    purpose: Builder-code emission via prettyplease.
  - path: crates/gpui-admin-ui
    purpose: "R5 shell (dock, follow, feedback), R6 views and forms, R8 diagnostics panel, R9 layout store."
  - path: crates/gpui-admin-ui/workspace-layout.schema.json
    purpose: JSON Schema 2020-12 envelope the R9 layout store reads (ADR-010). Companion rules are tech-spec/data-models/workspace-layout.md.
    exists: true
  - path: crates/gpui-admin-conformance
    purpose: "C1 harness: obligations, scripted backend, and fixtures."
  - path: crates/gpui-admin-provider-supabase
    purpose: "PostgREST transport (Range-header windows at P0, Realtime feed at P1). Consumes only public contracts."
  - path: examples
    purpose: Example applications.
  - path: examples/showcase
    purpose: "CAP-1001 app: composition of the workspace crates."
  - path: backends
    purpose: Repo-contained backend fixtures.
    exists: true
  - path: backends/showcase
    purpose: "compose.yaml for postgres:17.7, postgrest/postgrest:v13.0.7, and Chainguard MinIO by digest (ADR-008 as amended). The seed DDL is backends/showcase/init/showcase-backend.sql, followed by showcase-seed.sql."
    exists: true
  - path: backends/showcase/init
    purpose: "PostgreSQL init directory, applied in filename order: showcase-backend.sql (normative DDL), then showcase-seed.sql."
    exists: true
  - path: docs
    purpose: getting-started (CAP-1002 30-minute path) and provider-authoring.
    exists: false
  - path: ".github/workflows"
    purpose: "ci.yml runs fmt, clippy, build, and test. release-plz.yml is not in the tree yet."
live_verification:
  - name: showcase-stack
    surface: http
    launch: cargo run -p gpui-admin-cli -- showcase up
    doctor: "curl -sf localhost:3000/users?limit=1"
    drive: "curl -sf localhost:3000/users?limit=1"
    drive_kind: command
    evidence:
      kind: http_response
      ref: "http://localhost:3000/users?limit=1"
    cleanup: cargo run -p gpui-admin-cli -- showcase down
    exists: true
  - name: tracer-window
    surface: native
    launch: cargo run -p showcase --features tracer
    doctor: "pgrep -f 'showcase --features tracer'"
    drive: "Scroll an unloaded region of the tracer list. Quit and relaunch. Confirm placeholder rows, then real rows, and a restored dock."
    drive_kind: manual
    evidence:
      kind: screenshot
      ref: "tracer window showing placeholder rows, then real rows, and a restored dock"
    cleanup: "pkill -f 'showcase --features tracer'"
    exists: true
commit_convention: "Conventional Commits, `type: subject` with an optional scope, matching the repository history (for example `docs(tech-spec): ...`). Epic branches use type/description names. An epic merges as one squash pull request (Epic A)."
---
# Guidelines — Structure & Standards

## Project Structure

Cargo workspace. Crate names = reserved crates.io family (verified unclaimed 2026-07-09). Mapping to logical containers in parentheses.

```
gpui-admin/
├── Cargo.toml                      # workspace root: members, [workspace.dependencies],
│                                   # [workspace.lints], shared metadata
├── Cargo.lock                      # committed
├── rust-toolchain.toml             # 1.100.0 + rustfmt/clippy/rust-analyzer
├── LICENSE-MIT
├── README.md                       # identity, quickstart, pre-1.0 churn policy
├── crates/
│   ├── gpui-admin/                 # facade: prelude re-exports of core+ui+macros;
│   │                               # what Adopters `cargo add`
│   ├── gpui-admin-core/            # R1 Provider Gateway, R2 Replica, R3 Mutation
│   │   ├── src/
│   │   │   ├── provider/           #   contract traits, error taxonomy, capabilities,
│   │   │   │                       #   reqwest HttpClient adapter (own tokio thread)
│   │   │   ├── replica/            #   record store, query entries, overlay, invalidation
│   │   │   ├── mutation/           #   staged/undo/FIFO/settlement (R3)
│   │   │   ├── registry/           #   R4 airlocks, warmth, boot assertions
│   │   │   ├── resource/           #   typed builder authoring surface (resource/mod.rs)
│   │   │   ├── session/            #   R7 auth surface, none-mode
│   │   │   └── diag/               #   R8 introspection traits + tracing helpers
│   │   └── tests/                  #   headless #[gpui::test] state-machine suites
│   ├── gpui-admin-macros/          # B4 derivation proc-macros (consume committed schema.rs)
│   ├── gpui-admin-cli/             # B1+B3; [[bin]] name = "gpui-admin" (ADR-007)
│   │   └── src/
│   │       ├── introspect/         #   postgres/ (catalog), openapi/ (document) frontends
│   │       ├── snapshot/           #   neutral schema.rs emission (snapshot/emit.rs)
│   │       └── scaffold/           #   builder-code emission via prettyplease
│   ├── gpui-admin-ui/              # R5 Shell (dock, follow, feedback), R6 Views & Forms,
│   │                               # R8 diagnostics panel, R9 layout store
│   ├── gpui-admin-conformance/     # C1 harness: obligations, scripted backend, fixtures
│   └── gpui-admin-provider-supabase/ # PostgREST transport (Range-header windows P0,
│                                   # Realtime feed P1); consumes only public contracts
├── examples/
│   └── showcase/                   # CAP-1001 app: composition of everything above
├── backends/
│   └── showcase/                   # compose.yaml (PostgreSQL 17 + PostgREST 13 + MinIO)
│       └── init/
│           └── showcase-backend.sql  # normative seed DDL
├── docs/                           # getting-started (CAP-1002 30-min path), provider-authoring
└── .github/workflows/              # ci.yml (fmt, clippy, test, conformance), release-plz.yml
```

**Dependency direction (enforced by crate graph):** `cli` and `conformance` never depend on `ui`; `core` depends on the gpui substrate but never on `gpui-component`; `provider-supabase` (and the `conformance` harness) depend on `core`'s public contracts plus the injected-`HttpClient` trait source solely to name/implement it (ADR-003; source verdict per ADR-011's re-pin ticket) — no other substrate privilege, keeping first-party Providers unprivileged (CAP-603/604); `macros` is a dependency of the Adopter's app crate, not of `core`. The substrate family is frozen together (ADR-011): registry releases where they carry the planned features, dual-location git at a 40-hex `rev` only for unreleased members; CI fails any git dependency without a frozen `rev`. Hermeticity discipline (NFC-11) is upheld via committed lockfile + `cargo vendor`, whatever the source. The workspace allows the cargo `unused_dependencies` lint: only a dependency-baseline epic edits manifests (EPIC-P for the workspace, EPIC-T for the CLI transport and YAML crates), so crates declare their planned dependencies before their modules use them.

**Scalar baseline.** `uuid`, `time`, and `rust_decimal` are workspace dependencies (`tech-spec/stack.yaml`). The Snapshot exemplar and Provider `FilterValue` share them: `uuid::Uuid`, `time::OffsetDateTime`, and `rust_decimal::Decimal`. Direct requirements: `uuid` 1.23.4 (locked 1.29.3) with feature `serde` (not `v4`); `time` 0.3.55 with feature `serde` (not `formatting` or `parsing`); `rust_decimal` 1.43.0 at default features `serde` and `std`, which serialize `Decimal` as a string, and not `serde-float`. EPIC-P declared these three in `[workspace.dependencies]` and added `time` and `rust_decimal` to `Cargo.lock`; `uuid` was already a transitive lock entry. No later epic edits a manifest or `Cargo.lock`, except EPIC-T for the CLI transport and YAML crates. `Cargo.lock` locks `time` 0.3.55 and `rust_decimal` 1.43.0. `std::time::Duration` in the object-store and builder companions is the standard library, not the `time` crate.

## Developer Environment

A reproducible [devenv](https://devenv.sh) (Nix) shell provides the pinned Rust 1.100.0 toolchain and GPUI's native build dependencies — `wayland`, `libxkbcommon`, the xorg libs, `vulkan-loader`, `fontconfig`, and `freetype` on Linux; system frameworks on macOS. `rust-toolchain.toml` is the source of truth for non-Nix contributors — their local `rustup` selects `1.100.0` automatically; CI pins the same `1.100.0` explicitly in `ci.yml`, kept in lockstep with this file and `devenv.nix`. Enter with `devenv shell`; the `ci` script runs the full local gate (fmt, clippy `-D warnings`, build, test). CI runners are not under devenv and install the equivalent system libraries via `apt` on the Linux lane.

## Development and verification policy

The product is open source from the first release (`prd/vision.md`) and accepts contributions under the MIT license (README). Local verification is the four commands CI runs, with the toolchain already active: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo build --workspace --locked`, and `cargo test --workspace --locked`. Inside `devenv shell`, the `ci` script runs those four with `RUSTFLAGS=-D warnings`. The `devenv` binary is an environment prerequisite, not itself a verification command; it is not assumed to be on PATH.

`.github/workflows/ci.yml` runs on pushes to `master` and on pull requests, for `ubuntu-latest` and `macos-latest` (NFC-40). Jobs are fmt-check, clippy `-D warnings`, build, and test, all `--locked`. The workflow is read-only and is separate from release. `release-plz` publishes the crate family and is not coupled to this workflow; `release-plz.yml` is not in the tree (GA-A003 left it out of scope, and no active ticket creates it).

Contribution CI is those behavior checks. There is no coverage quota and no test-per-ticket rule. The testing expectations below are the ones the source guidelines require. The showcase probe `cargo run -p gpui-admin-cli -- showcase up && curl -sf localhost:3000/users?limit=1` is a verification command and passes since EPIC-E (evidence: `.constitution/evidence/GA-E003-live/`). The Linux CI lane starts the showcase stack before tests, best-effort; live introspection and equivalence halves print `SKIPPED` when the database is unreachable.

## Live verification

`showcase-stack` and `tracer-window` are declared in the front matter. `showcase-stack` exists since EPIC-E; `tracer-window` is `exists: false` until GA-C002 lands. Stage 4 cites a recipe from `live_probe` when it plans the owning ticket.

`showcase-stack` (surface http) is the compose data API behind the CLI `showcase` verb. Gap: a unit test does not start the compose stack. Launch is `cargo run -p gpui-admin-cli -- showcase up` (compose up; init applies `backends/showcase/init/showcase-backend.sql`). Doctor and drive are both `curl -sf localhost:3000/users?limit=1`: that seeded read is the readiness probe and the captured HTTP response body. Cleanup is `cargo run -p gpui-admin-cli -- showcase down`.

`tracer-window` (owner GA-C002, surface native) is the desktop tracer. Gap: a headless test does not show the frame. Launch is `cargo run -p showcase --features tracer`. Doctor is `pgrep -f 'showcase --features tracer'`, which exits 0 only when that process is up. Drive is manual: scroll an unloaded region, quit, and relaunch. The observations are placeholder rows, then real rows, and a restored dock. Declared evidence is a screenshot of those three. A log line that shows the same three facts is the same proof when a screenshot is not captured. Cleanup is `pkill -f 'showcase --features tracer'`, which exits the process.

The CLI command tree needs no recipe. `cargo test -p gpui-admin-cli cli::tree` drives the binary.

The Provider library surface needs no recipe. The conformance suite is the interface check.

Deep links have no local recipe. Epic G is deferred and has no ticket, so no active ticket can own an `exists: false` recipe. That gap stays until a ticket exists. GA-F007's `registry/assert.rs` is not the deep-link creator.

Object store, typed builder, schema snapshot, and workspace layout have no recipe. Their checks are contract tests, goldens, or a schema round-trip, which drive those artifacts directly.

## Infrastructure and distribution

Moved here from `stack.md` (the bill of materials and ADRs hold the pins and the decisions):

- **Object Store (P0, CAP-608):** first-party implementation against the S3-compatible API (operator preference appendix), exercised in CI against the compose MinIO; contract at `crates/gpui-admin-core/src/provider/object_store.rs` (shape in `tech-spec/contracts/object_store.md`).
- **CI:** GitHub Actions on `ubuntu-latest` and `macos-latest` (NFC-40: P0 platforms only; the Windows lane is P1). Jobs: fmt-check, clippy `-D warnings`, tests, and showcase build. The conformance suite runs against the compose backend on the Linux lane once that backend exists.
- **Showcase backend:** repo-contained `docker compose` — PostgreSQL 17 + PostgREST 13 + **MinIO** (S3-compatible Object Store for CAP-608) with the seeded schema (`backends/showcase/init/showcase-backend.sql`) (ADR-008 as amended). Reproducible on any contributor machine; a hosted demo instance is a later, separate concern.
- **Release:** `release-plz` for versioning and publishing the crate family; `Cargo.lock` is committed at the workspace root.
- **License:** `MIT` (operator decision, 2026-07-10; supersedes the earlier `MIT OR Apache-2.0`). MIT is compatible with the Apache-2.0-licensed substrate.

Pins were verified against crates.io and upstream source on 2026-07-09; substrate sourcing was re-decided on 2026-08-21 and revised on 2026-12-10 (ADR-011: family frozen together; the current freeze is all-registry, `gpui-pre` 0.3.16 with `gpui-component` 0.13.0). The scalar baseline was checked against crates.io and `Cargo.lock` on 2026-12-10 (`uuid` 1.23.4 then, 1.29.3 after the 2026-12-10 dependency refresh; `time` 0.3.55, `rust_decimal` 1.43.0). The ICU4X family (CAP-210) and `keyring` (CAP-702) serve P1 capabilities that no planned ticket owns, so they are not bill-of-materials rows; the ticket that adopts each adds its row with the locked version (D-Q3). The versions `stack.yaml` records for the substrate family are the ones `Cargo.lock` locks.

## Coding Standards

- **Formatting:** rustfmt defaults, checked in CI. No custom rustfmt.toml unless a rule earns an ADR.
- **Linting:** workspace-level `[workspace.lints]`: clippy `all` + `pedantic` (curated allows), `-D warnings` in CI. Library crates additionally deny `clippy::unwrap_used`, `clippy::expect_used` (structured errors only); binaries/tests exempt.
- **Unsafe:** `#![forbid(unsafe_code)]` in every crate. No exceptions at v0.x.
- **Public API docs:** `#![deny(missing_docs)]` in `gpui-admin`, `gpui-admin-core`, `gpui-admin-conformance` — the surfaces Adopters and Contributors read.
- **Errors:** the taxonomy in `crates/gpui-admin-core/src/provider` (shape in `tech-spec/contracts/provider.md`, plus `object_store.rs` for R10) is the only error currency crossing crate boundaries; `anyhow` confined to binaries.
- **CLI dependencies:** the CLI reads API descriptions with its order-preserving JSON reader (`introspect/openapi/json.rs`) and `yaml-rust2` (`hashlink::LinkedHashMap`) so JSON and YAML inputs emit byte-identical Snapshots, and uses pure-Rust `rustls` (`ureq` for HTTPS OpenAPI specs, `tokio-postgres-rustls` for PostgreSQL TLS) with no system OpenSSL. `gpui-admin scaffold` (`crates/gpui-admin-cli/src/scaffold/`) emits `prettyplease`-formatted declarations with explicit inferred defaults (CAP-103) and exit-4 overwrite refusal; `gpui-admin check` (`crates/gpui-admin-cli/src/cmd/check.rs`) shares the AST drift engine directly from `crates/gpui-admin-macros/src/drift.rs`.
- **Naming discipline:** code identifiers follow `.constitution/prd/glossary.md` (Vocabulary Drift Rule): `Provider`, `Replica`, `PendingChange`, `Snapshot`, `Scaffold`, `Workspace`, `Panel` — never the prohibited synonyms.

### Implemented subsystem patterns

Adopted from reconciled Waves (reports `2026-12-10-reconciliation-4.yaml` and `2026-12-10-reconciliation-5.yaml`):

- **Windowed list & dock persistence (EPIC-C, `74fb937`):** `WindowedTableModel` and `ReplicaTableDelegate` bind `gpui-component` `TableDelegate` to `QueryEntry::total()` and `Replica::plan_demand` with bounded `MemoizedWindow`, immediate `CellView::Placeholder` rows, and single-row `DriftError` containment. `LayoutStore` persists `WorkspaceLayoutFile` atomically (temp file + `sync_all` + rename, schema-checked via `schemars`), backs up unknown `format_version` envelopes to `.bak-vN`, and restores unknown `panel_kind` leaves as inert `PlaceholderPanel`s. `SPK-GA-C005` measured 10M-row random-access windowing at 16–23 µs p99 and confirmed GO without triggering RSK-03 sequential-frontier fallback.
- **Replica & Mutation Core (EPIC-D, `1c65227`):** `RecordStore` lives in `replica::store` (re-exported from `replica::entry` and `replica`), preserving EPIC-M signatures while adding `RangeSet` dedup, monotonic `Generation` counters with drop-to-cancel handles, `MemoizedView` in-place patching, and per-frame coalescing. `OverlayStack`, `ProvisionalBand`, `PerRecordFifo`, and settlement routing enforce subtraction-only rollback and strict per-record FIFO dispatch. `FieldSet` invalidation patches display-only changes in place with coarse fallback; `FreshnessTracker` uses RAII `ObservationGuard` and suspend-safe wall-clock revalidation; `FeedReconciler` absorbs duplicate/reordered events via bare LWW and marks warm observed queries stale on reconnect.
- **Derivation, drift, & boot assertions (EPIC-F, `d9ee483`):** Token-only `#[snapshot]` and `#[resource_snapshot]` derive `Create<Record>` (excluding `server_owned` fields, honoring `#[serde(rename)]`), `<Record>Field::ALL`, `FieldIdent`, `Resource`, the 128-field `FieldSet` width assertion, `DERIVED_META`, and `DerivedResource` without filesystem reads at expansion time. One shared AST-only drift engine (`crates/gpui-admin-macros/src/drift.rs`) powers both `#[check_drift]` compile-fail UI fixtures and offline `gpui-admin check` (exit 3, JSON/human), covering removed fields, nullability contradictions, string and turbofish `belongs_to::<Target>` relation targets, vanished projection fields, and nested or missing `SNAPSHOT_FORMAT` markers. `check_boot_registrations` / `assert_boot_registrations` validate resource keys, relation targets, panel kind uniqueness, snapshot format, and `FieldSet` width deterministically at startup via `BTreeMap`/`BTreeSet`. `SPK-GA-F006` measured a 200-resource (2,400-field) Snapshot at 0.24 s split-crate vs 3.87 s monolithic single-declaration rebuild (both under NFC-10's 30 s budget), recommending a split schema crate for large adopters while retaining single-crate support for small adopters and defining CI trend metrics `derivation_incremental_check_ms_200_resources` and `derivation_cold_check_ms_200_resources`.

### Testing expectations

- R2/R3 state machines: deterministic `#[gpui::test]` suites with scripted Providers and simulated time; the interleaving cases from RSK-01 (settlement × feed × invalidation) each get named tests.
- Both introspection frontends run against **one shared fixture corpus** with `insta` golden Snapshots (RSK-04); Scaffolder output is golden-tested the same way.
- The Conformance Suite is executable documentation: every Provider-contract obligation exists as a suite check before or with the code implementing it (RSK-07 atomicity).
- Perf gates from constraints run as benches on the tracer-bullet path: windowed scroll fixture at envelope scale (NFC-01) and incremental-build timing (NFC-10) tracked in CI as trend metrics, hard-failed on gross regression.

### Observability hooks

- Every Operator-initiated action opens a `tracing` span (`action.*`) whose id propagates through Gateway requests (`provider.*`), overlay transitions (`mutation.*`), and install/invalidate events (`replica.*`) — the R8 correlation contract. Span/field names are stable API for the diagnostics panel.
- No `println!`/`eprintln!` in library code; `tracing` macros only. Secret-classified values are redacted at the Gateway boundary by construction (RSK-10).

### Migration & compatibility rules

- Provider contract or builder-surface change → paired Conformance/golden-test change + release-note migration entry (Compatibility Policy §3).
- Snapshot format change → format-marker bump + CLI/derivation cross-check error message (Policy §4).
- Layout persistence change → version bump + migration in the R9 loader; restoration never fails (Policy §5, RSK-08).
