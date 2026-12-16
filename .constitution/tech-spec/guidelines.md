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
  - name: test
    label: "Workspace Shell (contracts/shell.md)"
    command: "cargo test --locked -p gpui-admin-ui shell::"
    exists: true
  - name: test
    label: "Form input catalog (contracts/form-input-catalog.md)"
    command: "cargo test --locked -p gpui-admin-ui form::"
    exists: true
  - name: test
    label: "Replica query entry (contracts/replica-entry.md)"
    command: "cargo test --locked -p gpui-admin-core replica::"
    exists: true
  - name: test
    label: "CLI crate, all tests (contracts/cli.md; live halves need the showcase stack)"
    command: cargo test --locked -p gpui-admin-cli
    exists: true
  - name: test
    label: "PostgreSQL Provider tests including conformance against compose (ADR-012)"
    command: cargo test --locked -p gpui-admin-provider-postgres
    exists: false
    owner: GA-K001
  - name: test
    label: "S3 Object Store tests including the port suite against compose MinIO (ADR-014)"
    command: cargo test --locked -p gpui-admin-object-store-s3
    exists: false
    owner: GA-N001
  - name: test
    label: "Presentation module (ADR-013, contracts/presentation.md)"
    command: "cargo test --locked -p gpui-admin-core present::"
    exists: false
    owner: GA-G004
  - name: test
    label: "Connectivity state machine (contracts/connectivity.md)"
    command: "cargo test --locked -p gpui-admin-core provider::connectivity"
    exists: false
    owner: GA-G003
  - name: test
    label: "Deep-link parser and emitter (contracts/deep_link.md)"
    command: "cargo test --locked -p gpui-admin-core registry::deep_link"
    exists: false
    owner: GA-X003
  - name: test
    label: "Drafts store (ADR-015, data-models/drafts.md)"
    command: "cargo test --locked -p gpui-admin-ui drafts::"
    exists: false
    owner: GA-V001
  - name: test
    label: "Composition API (ADR-016, contracts/composition.md)"
    command: "cargo test --locked -p gpui-admin-ui app::"
    exists: false
    owner: GA-J001
  - name: test
    label: "Drift engine crate (R17)"
    command: cargo test --locked -p gpui-admin-drift
    exists: false
    owner: GA-I001
  - name: other
    label: "Composed-showcase meter run on reference hardware, local only (NFC-01, NFC-02, NFC-05, NFC-03/04 sampling); writes results under ~/.cache, recorded in an evidence manifest"
    command: "cargo run --release --locked -p showcase --features meters -- --meter all"
    exists: false
    owner: GA-Z003
layout:
  - path: Cargo.toml
    purpose: "Workspace root: members, [workspace.dependencies] (shared and merge-resolved under R16b), [workspace.lints], shared metadata."
  - path: Cargo.lock
    purpose: "Committed lockfile, shared and merge-resolved under R16b: regenerated by cargo on rebase, never hand-merged. Compatibility Policy section 2 and hermetic builds."
  - path: rust-toolchain.toml
    purpose: "Rust 1.100.0 plus rustfmt, clippy, and rust-analyzer. Source of truth for non-Nix contributors."
  - path: LICENSE-MIT
    purpose: MIT license text. Apache-2.0 was removed in v0.1.1.
  - path: README.md
    purpose: "Identity, quickstart, and the pre-1.0 breaking-change policy."
  - path: crates
    purpose: Workspace member crates.
  - path: crates/gpui-admin
    purpose: "Facade: re-exports only. The prelude names the composition API (gpui-admin-ui::app, ADR-016), the builder vocabulary, Secret, and the derivation macros; modules re-export the Provider and Object Store ports and the scalar and serde crates that Snapshots name (X4); a hidden module carries macro glue. What Adopters cargo add."
  - path: crates/gpui-admin-core
    purpose: "R1 Provider Gateway, R2 Replica, R3 Mutation Coordinator, R4 Registry, and the presentation module."
  - path: crates/gpui-admin-core/src
    purpose: Core library sources.
  - path: crates/gpui-admin-core/src/provider
    purpose: "Contract traits, error taxonomy, capabilities, the reqwest HttpClient adapter (http.rs), the Object Store port (object_store.rs, tech-spec/contracts/object_store.md), and, as they land, the public DedicatedRuntime (ADR-014), Secret (ADR-016), and the per-binding connectivity state machine (connectivity.rs, tech-spec/contracts/connectivity.md). Module root is mod.rs (tech-spec/contracts/provider.md)."
  - path: crates/gpui-admin-core/src/present
    purpose: "Pure, headless presentation: zone resolution through jiff, canonical value text, and parsing for every Field kind (ADR-013, tech-spec/contracts/presentation.md)."
    exists: false
  - path: crates/gpui-admin-core/src/replica
    purpose: "Record store, query entries, overlay, and invalidation."
  - path: crates/gpui-admin-core/src/mutation
    purpose: "Staged changes, undo window, per-Record FIFO, and settlement (R3)."
  - path: crates/gpui-admin-core/src/registry
    purpose: "R4 airlocks, warmth, and boot assertions (assert.rs). The deep-link parser and emitter land here as deep_link.rs (tech-spec/contracts/deep_link.md)."
  - path: crates/gpui-admin-core/src/resource
    purpose: "Typed builder authoring surface, built by EPIC-R: mod.rs, builder.rs, view.rs, value.rs, relation.rs, registration.rs (tech-spec/contracts/resource_builder.md)."
  - path: crates/gpui-admin-core/src/session
    purpose: R7 auth surface and none-mode.
    exists: false
  - path: crates/gpui-admin-core/src/diag
    purpose: R8 introspection traits and tracing helpers.
    exists: false
  - path: crates/gpui-admin-core/tests
    purpose: "Headless gpui::test state-machine suites."
  - path: crates/gpui-admin-drift
    purpose: "Internal library holding the AST drift engine that gpui-admin-macros and gpui-admin-cli both depend on (R17), replacing the #[path] include of crates/gpui-admin-macros/src/drift.rs in cmd/check.rs so cargo package can build both."
    exists: false
  - path: crates/gpui-admin-macros
    purpose: B4 derivation proc-macros. They consume the committed schema.rs and emit the Snapshot namespace marker (ADR-016).
  - path: crates/gpui-admin-cli
    purpose: B1 and B3. Binary name gpui-admin (ADR-007).
  - path: crates/gpui-admin-cli/src
    purpose: "CLI sources: introspect, snapshot, scaffold, and check."
  - path: crates/gpui-admin-cli/src/introspect
    purpose: postgres catalog frontend and openapi document frontend.
  - path: crates/gpui-admin-cli/src/snapshot
    purpose: Neutral schema.rs emission. emit.rs writes the format-2 exemplar kept in tech-spec/data-models/schema-snapshot.md; format 3 is decided there.
  - path: crates/gpui-admin-cli/src/scaffold
    purpose: Builder-code emission via prettyplease.
  - path: crates/gpui-admin-ui
    purpose: "R5 shell (dock, follow, edit focus, sidebar, connectivity indicator), R6 views and forms, R9 layout and Drafts stores, and the composition API. R8's diagnostics panel is outside the P0 horizon."
  - path: crates/gpui-admin-ui/src/shell
    purpose: "Dock panel registry, layout restore, and the Shell behavior of tech-spec/contracts/shell.md."
  - path: crates/gpui-admin-ui/src/form
    purpose: "FieldMachine and the declaration-derived input catalog (tech-spec/contracts/form-input-catalog.md)."
  - path: crates/gpui-admin-ui/src/app
    purpose: "Adopter composition API: AdminApp, AppBuilder, Binding, LocalState, BootError (ADR-016, tech-spec/contracts/composition.md). Re-exported by the facade."
    exists: false
  - path: crates/gpui-admin-ui/src/drafts
    purpose: "Drafts store: persisted types, filesystem engine and writer thread, GPUI glue for debounce, restore, and quit flush (ADR-015, tech-spec/data-models/drafts.md)."
    exists: false
  - path: crates/gpui-admin-ui/workspace-layout.schema.json
    purpose: JSON Schema 2020-12 envelope the R9 layout store reads (ADR-010). Companion rules are tech-spec/data-models/workspace-layout.md.
  - path: crates/gpui-admin-ui/drafts.schema.json
    purpose: "JSON Schema 2020-12 generated by schemars from the Drafts persisted types (ADR-015). Companion rules are tech-spec/data-models/drafts.md."
    exists: false
  - path: crates/gpui-admin-conformance
    purpose: "C1 harness: obligations, scripted backend, fixtures, MockProvider, and the generic Object Store port suite (ADR-014)."
  - path: crates/gpui-admin-provider-postgres
    purpose: "First-party PostgreSQL Provider over tokio-postgres with rustls, one DedicatedRuntime and pool per Provider Binding (ADR-012, tech-spec/contracts/provider-postgres.md). Replaces crates/gpui-admin-provider-supabase, which the Provider work removes from the workspace. Consumes only core's public contracts."
    exists: false
  - path: crates/gpui-admin-object-store-s3
    purpose: "Opt-in first-party S3-compatible Object Store with own SigV4 signing (ADR-014, tech-spec/contracts/object-store-s3.md). Consumes only core's public contracts."
    exists: false
  - path: examples
    purpose: Example applications.
  - path: examples/showcase
    purpose: "Today the tracer-bullet slice (feature tracer) over MockProvider. The final showcase (CAP-059) composes every P0 capability through the composition API against two PostgreSQL bindings (databases showcase and billing), MinIO, and the grown schema, and runs the NFC meters (R18)."
  - path: "examples/<feature>"
    purpose: "One binary per UI feature (R18), package name example-<feature>, publish = false, running against MockProvider with synthetic data and emitting example_probe log lines for the observations its recipe names. Built by the UI work that owns the feature."
    exists: false
  - path: backends
    purpose: Repo-contained backend fixtures.
  - path: backends/showcase
    purpose: "compose.yaml for postgres:17.7, postgrest/postgrest:v13.0.7, and Chainguard MinIO by digest (ADR-008 as amended): the introspection source, the PostgreSQL Provider's CI Backend, and the Object Store test target."
  - path: backends/showcase/init
    purpose: "PostgreSQL init directory for database showcase, applied in filename order on first start and by showcase seed in one transaction: showcase-backend.sql (normative DDL), then showcase-seed.sql. Planned: a first-start .sh script, skipped by seed, that creates database billing and applies init-billing/ in its own session."
  - path: backends/showcase/init-billing
    purpose: "Planned DDL and seed for database billing (R19, tech-spec/data-models/billing-backend.md), mounted read-only outside the entrypoint directory, applied on first start by the init script and reset by showcase seed in its own session, never inside the showcase transaction."
    exists: false
  - path: docs
    purpose: "Onboarding guide (CAP-060): the getting-started path an Adopter, or a fresh agent in a clean container (R13), follows verbatim to a working admin over a PostgreSQL schema in under 30 minutes, including the split schema crate advice for large schemas (SPK-GA-F006); and provider-authoring."
    exists: false
  - path: ".github/workflows"
    purpose: "ci.yml runs fmt, clippy, build, and test on Linux and macOS, with the compose stack required and SKIPPED forbidden on Linux. release-plz.yml is not in the tree yet."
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
  - name: feature-example-window
    surface: native
    launch: "cargo run --locked -p example-<feature>"
    doctor: "pgrep -f 'example-<feature>'"
    drive: "Exercise the feature's observations as its owning ticket lists them in the mapped window (Linux on Wayland or X11, or macOS), quitting and relaunching when restoration is part of the feature."
    drive_kind: manual
    evidence:
      kind: log_line
      ref: "example_probe event=<observation> lines for each listed observation, plus a screenshot when the observation is visual only"
    cleanup: "pkill -f 'example-<feature>'"
    exists: false
    owner: GA-J006
  - name: deep-link-entry
    surface: native
    launch: "cargo run --locked -p example-deep-link"
    doctor: "pgrep -f 'example-deep-link'"
    drive: "Paste a record link and a list link with a typed filter, sort, and search into in-app entry; confirm each opens one primary panel in a fresh Workspace window with the query applied, that an unknown resource key opens the not-found panel, and that an unparseable filter part is reported and dropped."
    drive_kind: manual
    evidence:
      kind: log_line
      ref: "example_probe event=deep_link_opened kind=<record|list> workspace=<new id> lines, and the not-found and dropped-part notices"
    cleanup: "pkill -f 'example-deep-link'"
    exists: false
    owner: GA-X004
  - name: postgres-conformance
    surface: library
    launch: "docker compose -f backends/showcase/compose.yaml up --detach --wait"
    doctor: "docker compose -f backends/showcase/compose.yaml exec -T db pg_isready -h 127.0.0.1 -U postgres -d showcase"
    drive: "GPUI_ADMIN_TEST_PG_URL=postgres://postgres:postgres@127.0.0.1:5432/showcase GPUI_ADMIN_REQUIRE_PG=1 cargo test --locked -p gpui-admin-provider-postgres -- --nocapture"
    drive_kind: command
    evidence:
      kind: log_line
      ref: "test result: ok for the conformance test, every obligation Passed except undeclared cursor and feed obligations, and no SKIPPED marker"
    cleanup: "docker compose -f backends/showcase/compose.yaml down"
    exists: false
    owner: GA-L004
  - name: s3-port-suite
    surface: library
    launch: "docker compose -f backends/showcase/compose.yaml up --detach --wait"
    doctor: "curl -sf http://127.0.0.1:9000/minio/health/live"
    drive: "GPUI_ADMIN_TEST_S3_ENDPOINT=http://127.0.0.1:9000 GPUI_ADMIN_REQUIRE_S3=1 cargo test --locked -p gpui-admin-object-store-s3 -- --nocapture"
    drive_kind: command
    evidence:
      kind: log_line
      ref: "test result: ok for the port suite against MinIO, with no SKIPPED marker and no incomplete multipart upload left in the test bucket"
    cleanup: "docker compose -f backends/showcase/compose.yaml down"
    exists: false
    owner: GA-N004
  - name: onboarding-walkthrough
    surface: other
    launch: "docker compose -f backends/showcase/compose.yaml up --detach --wait"
    doctor: "docker compose -f backends/showcase/compose.yaml exec -T db pg_isready -h 127.0.0.1 -U postgres -d showcase"
    drive: "A fresh agent with no repository context starts a clean container that has only the Rust toolchain, a display or virtual framebuffer, and network reach to the sample PostgreSQL, and follows docs/ verbatim: install, introspect, scaffold, compose, build, launch, browse, and save one edit. It records each step, every deviation from the text, and the wall-clock from the first command to the first edited Record."
    drive_kind: manual
    evidence:
      kind: file
      ref: ".constitution/evidence/<ticket>/manifest.yaml with the steps, deviations, and wall-clock (under 30 minutes), plus a screenshot of the working admin"
    cleanup: "docker compose -f backends/showcase/compose.yaml down"
    exists: false
    owner: GA-Y002
  - name: showcase-window
    surface: native
    launch: "cargo run --locked -p showcase"
    doctor: "pgrep -f 'target/.*/showcase'"
    drive: "With the showcase stack seeded (showcase-stack recipe), walk every P0 capability the composed showcase demonstrates against the default and billing PostgreSQL bindings and the compose MinIO, as GA-Z001 lists them, in the mapped window (Linux on Wayland or X11, or macOS), including quit and relaunch for restoration."
    drive_kind: manual
    evidence:
      kind: log_line
      ref: "showcase_probe event=<observation> lines for each listed observation, plus screenshots for visual-only observations"
    cleanup: "pkill -f 'target/.*/showcase'"
    exists: false
    owner: GA-Z001
commit_convention: "Conventional Commits, `type: subject` with an optional scope, matching the repository history (for example `docs(tech-spec): ...`). Epic branches use type/description names. An epic merges as one squash pull request (Epic A)."
---
# Guidelines — Structure & Standards

## Project Structure

Cargo workspace. Crate names = reserved crates.io family (verified unclaimed 2026-07-09; `gpui-admin-provider-postgres` checked unclaimed 2026-12-10). Mapping to logical containers in parentheses. Paths marked *planned* do not exist yet.

```
gpui-admin/
├── Cargo.toml                      # workspace root: members, [workspace.dependencies],
│                                   # [workspace.lints], shared metadata
├── Cargo.lock                      # committed; shared and merge-resolved (R16b)
├── rust-toolchain.toml             # 1.100.0 + rustfmt/clippy/rust-analyzer
├── LICENSE-MIT
├── README.md                       # identity, quickstart, pre-1.0 churn policy
├── crates/
│   ├── gpui-admin/                 # facade: re-exports only (composition API, prelude);
│   │                               # what Adopters `cargo add`
│   ├── gpui-admin-core/            # R1 Gateway, R2 Replica, R3 Mutation, R4 Registry
│   │   ├── src/
│   │   │   ├── provider/           #   contract, taxonomy, capabilities, HTTP adapter,
│   │   │   │                       #   Object Store port; planned: DedicatedRuntime,
│   │   │   │                       #   Secret, connectivity.rs
│   │   │   ├── present/            #   planned: zones, canonical text, parsing (ADR-013)
│   │   │   ├── replica/            #   record store, query entries, overlay, invalidation
│   │   │   ├── mutation/           #   staged/undo/FIFO/settlement (R3)
│   │   │   ├── registry/           #   R4 airlocks, boot assertions; planned: deep_link.rs
│   │   │   ├── resource/           #   typed builder authoring surface
│   │   │   ├── session/            #   R7 auth surface, none-mode (P1, not planned)
│   │   │   └── diag/               #   R8 introspection (outside the P0 horizon)
│   │   └── tests/                  #   headless state-machine suites
│   ├── gpui-admin-drift/           # planned: shared AST drift engine (R17)
│   ├── gpui-admin-macros/          # B4 derivation proc-macros (consume committed schema.rs)
│   ├── gpui-admin-cli/             # B1+B3; [[bin]] name = "gpui-admin" (ADR-007)
│   │   └── src/
│   │       ├── introspect/         #   postgres (catalog), openapi (document) frontends
│   │       ├── snapshot/           #   neutral schema.rs emission (snapshot/emit.rs)
│   │       ├── scaffold/           #   builder-code emission via prettyplease
│   │       └── cmd/                #   command dispatch, check, showcase
│   ├── gpui-admin-ui/              # R5 Shell, R6 Views & Forms, R9 stores
│   │   └── src/
│   │       ├── shell/ form/ list/  #   built (EPIC-C, EPIC-M)
│   │       ├── state_store.rs      #   layout store (ADR-010)
│   │       ├── drafts/             #   planned: Drafts store (ADR-015)
│   │       └── app/                #   planned: composition API (ADR-016)
│   ├── gpui-admin-conformance/     # C1 harness: obligations, MockProvider, port suites
│   ├── gpui-admin-provider-postgres/  # planned: first-party PostgreSQL Provider (ADR-012)
│   └── gpui-admin-object-store-s3/ # planned: opt-in S3-compatible Object Store (ADR-014)
├── examples/
│   ├── <feature>/                  # planned: one MockProvider binary per UI feature (R18)
│   └── showcase/                   # tracer today; final CAP-059 composition later
├── backends/
│   └── showcase/                   # compose.yaml (PostgreSQL 17.7, PostgREST 13.0.7, MinIO)
│       ├── init/                   # showcase-backend.sql, showcase-seed.sql;
│       │                           # planned: first-start script creating billing
│       └── init-billing/           # planned: billing-backend.sql (R19)
├── docs/                           # planned: onboarding guide (CAP-060), provider-authoring
└── .github/workflows/              # ci.yml
```

`crates/gpui-admin-provider-supabase` is a four-line stub that the PostgreSQL Provider work removes from the workspace (ADR-012); no work extends it.

**Dependency direction (enforced by crate graph):** `cli` and `conformance` never depend on `ui`; `core` depends on the gpui substrate but never on `gpui-component`; `core::present` is headless and uses no `gpui` type; the PostgreSQL Provider and the S3 Object Store depend only on `core`'s public contracts (never on `gpui`, `gpui-component`, or `gpui_http_client`), keeping first-party adapters unprivileged; the `conformance` harness depends on `core` plus the injected-`HttpClient` trait source solely to name and implement it (ADR-003); `macros` and `cli` share `gpui-admin-drift` once R17 lands; `macros` is a dependency of the Adopter's app crate, not of `core`; the facade depends on `core`, `ui`, and `macros` and re-exports them, and nothing in the workspace depends on the facade except examples. The substrate family is frozen together (ADR-011): registry releases where they carry the planned features, dual-location git at a 40-hex `rev` only for unreleased members; CI fails any git dependency without a frozen `rev`. Hermeticity discipline (NFC-11) is upheld via committed lockfile + `cargo vendor`, whatever the source.

**Manifest and lockfile ownership (R16, R16b, `reports/2026-12-10-interview-tasks.md`).** Each epic owns the manifests of the crates it owns and adds the dependencies its modules use, at the versions `stack.yaml` pins; a crate absent from `stack.yaml` needs a Stage 3 row first. The root `[workspace.dependencies]` table and `Cargo.lock` are shared and merge-resolved: no epic owns them, an epic may append its pinned rows, and `Cargo.lock` regenerates through cargo. The root `[workspace] members` list follows the same rule: an epic that creates a crate appends its path, and a conflict is resolved on rebase by keeping both entries. A conflict in either is resolved on rebase by re-applying the appended rows and re-running cargo (`cargo update -w` or the build that refreshes the lock), never by hand-merging the lockfile. The workspace still allows the cargo `unused_dependencies` lint (`Cargo.toml`), a leftover of the retired dependency-baseline rule; an epic may tighten it for the crates it owns.

**Scalar baseline.** `uuid`, `time`, and `rust_decimal` are workspace dependencies (`tech-spec/stack.yaml`). The Snapshot exemplar and Provider `FilterValue` share them: `uuid::Uuid`, `time::OffsetDateTime`, and `rust_decimal::Decimal`. Direct requirements: `uuid` 1.23.4 (locked 1.29.3) with feature `serde` (not `v4`); `time` 0.3.55 with feature `serde` (not `formatting` or `parsing`); `rust_decimal` 1.43.0 at default features `serde` and `std`, which serialize `Decimal` as a string, and not `serde-float`. The PostgreSQL Provider crate enables `db-tokio-postgres` on its own `rust_decimal` dependency (ADR-012). `jiff` stays a private dependency of `core::present` and never replaces these scalars in a public signature (ADR-013). `std::time::Duration` in the object-store and builder companions is the standard library, not the `time` crate.

**Feature examples (R18).** Each UI epic verifies its feature on its own binary under `examples/<feature>/` (package `example-<feature>`, `publish = false`), against `MockProvider` and synthetic data, plus public-interface tests. An example composes through the composition API once it exists (ADR-016) and logs one `example_probe event=<observation> ...` line per observation its recipe names, the pattern the tracer's `tracer_probe` lines established. Examples read no environment variable for configuration except what a recipe passes explicitly. The final showcase epic (CAP-059) composes every feature into `examples/showcase` against the PostgreSQL Provider and the grown compose schema and runs the NFC meters.

## Developer Environment

A reproducible [devenv](https://devenv.sh) (Nix) shell provides the pinned Rust 1.100.0 toolchain and GPUI's native build dependencies — `wayland`, `libxkbcommon`, the xorg libs, `vulkan-loader`, `fontconfig`, and `freetype` on Linux; system frameworks on macOS. `rust-toolchain.toml` is the source of truth for non-Nix contributors — their local `rustup` selects `1.100.0` automatically; CI pins the same `1.100.0` explicitly in `ci.yml`, kept in lockstep with this file and `devenv.nix`. Enter with `devenv shell`; the `ci` script runs the full local gate (fmt, clippy `-D warnings`, build, test). CI runners are not under devenv and install the equivalent system libraries via `apt` on the Linux lane. Since the R21 fast-lane fix the root `gpui_platform` row enables `x11` and `wayland`, so a Linux build maps a real window on either display server.

## Development and verification policy

The product is open source from the first release (`product/vision.md`) and accepts contributions under the MIT license (README). Local verification is the four commands CI runs, with the toolchain already active: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo build --workspace --locked`, and `cargo test --workspace --locked`. Inside `devenv shell`, the `ci` script runs those four with `RUSTFLAGS=-D warnings`. The `devenv` binary is an environment prerequisite, not itself a verification command; it is not assumed to be on PATH.

`.github/workflows/ci.yml` runs on pushes to `master` and on pull requests, for `ubuntu-latest` and `macos-latest` (NFC-40). Jobs are fmt-check, clippy `-D warnings`, build, and test, all `--locked`. The workflow is read-only and is separate from release. `release-plz` publishes the crate family and is not coupled to this workflow; `release-plz.yml` is not in the tree (GA-A003 left it out of scope, and no active ticket creates it).

Contribution CI is those behavior checks. There is no coverage quota and no test-per-ticket rule. The testing expectations below are the ones the source guidelines require. The showcase probe `cargo run -p gpui-admin-cli -- showcase up && curl -sf localhost:3000/users?limit=1` is a verification command and passes since EPIC-E (evidence: `.constitution/evidence/GA-E003-live/`).

**Linux lane: live stack required, skips forbidden (adopted from EPIC-T, reconciliation-3).** The Linux job starts the compose stack with `docker compose -f backends/showcase/compose.yaml up --detach --wait` as a required step, runs `cargo test --workspace --locked -- --nocapture`, and fails when the output contains a `SKIPPED` marker (`.github/workflows/ci.yml`). macOS runners have no Docker and run the halves that need no stack. Every live suite follows the same shape: it reads its endpoint from an environment variable (`GPUI_ADMIN_TEST_PG_URL` for the PostgreSQL Provider, `GPUI_ADMIN_TEST_S3_ENDPOINT` and companions for the S3 port suite) and prints `SKIPPED` and passes when the endpoint is unreachable, so the existing grep gate is what fails the Linux run. Decided, not built: a `GPUI_ADMIN_REQUIRE_*` variable per suite (`GPUI_ADMIN_REQUIRE_PG`, `GPUI_ADMIN_REQUIRE_S3`) that makes the test itself fail instead of skipping, set by the Linux job; nothing in `ci.yml` or `crates/` defines one today. The PostgreSQL Provider work and the S3 Object Store work each add their variable to their test and to the Linux job in `ci.yml` (owners assigned by Stage 4); until then the grep gate alone enforces the rule. Timing measurements (NFC-10 build trend, the 10M-row probe) are local benchmarks recorded as evidence, not CI gates, because shared runners give unreliable timings.

## Live verification

Recipes are declared in the front matter. Stage 4 cites a recipe from `live_probe` acceptance when it plans the owning ticket; a recipe with `exists: false` is made runnable by that ticket.

`showcase-stack` (surface http, exists since EPIC-E) is the compose data API behind the CLI `showcase` verb. Gap: a unit test does not start the compose stack. Launch is `cargo run -p gpui-admin-cli -- showcase up` (compose up; init applies `backends/showcase/init/` in filename order). Doctor and drive are both `curl -sf localhost:3000/users?limit=1`: that seeded read is the readiness probe and the captured HTTP response body. Cleanup is `cargo run -p gpui-admin-cli -- showcase down`.

`tracer-window` (surface native, exists since GA-C002; evidence `.constitution/evidence/GA-C002-live/`) is the desktop tracer. Gap: a headless test does not show the frame. Launch is `cargo run -p showcase --features tracer`. Doctor is `pgrep -f 'showcase --features tracer'`. Drive is manual: scroll an unloaded region, quit, and relaunch. The observations are placeholder rows, then real rows, and a restored dock. Declared evidence is a screenshot of those three; the tracer's `tracer_probe event=dock_mounted restored_from_disk=true` log line is the same proof for the restored dock when a screenshot is not captured. GA-C002's Linux evidence observed a headless run, because the `gpui_platform` row then enabled no display backend; since R21 the tracer maps a native Wayland window, and an X11 window through XWayland with `WAYLAND_DISPLAY` unset (verified on Hyprland with AMD RADV, `reports/2026-12-10-interview-tasks.md` addendum). The tracer window still reports an empty title and window class until the composition API sets them (ADR-016). Cleanup is `pkill -f 'showcase --features tracer'`.

`feature-example-window` (surface native, planned) generalizes the tracer recipe to every `examples/<feature>/` binary (R18). Gap: headless tests drive state machines, not the mapped window, focus, and dock the Operator sees. The owning ticket substitutes its feature name and lists the observations; the evidence is the `example_probe` lines for those observations, plus a screenshot when an observation is visual only. Linux maps real windows since R21, so the recipe runs on Linux and macOS alike.

`deep-link-entry` (surface native, planned) covers in-app Deep Link entry. Gap: `registry::deep_link` tests cover the grammar, not the Shell opening one primary Panel in a fresh Workspace. OS-level scheme handling is P1 (CAP-040) and has no recipe.

`postgres-conformance` (surface library, planned) runs the PostgreSQL Provider's conformance and live probes against compose PostgreSQL. Gap: translator goldens and `MockProvider` cannot show the wire behavior, SQLSTATE attribution, or cancellation. Skips are forbidden: the drive sets `GPUI_ADMIN_REQUIRE_PG=1`, which the owning work defines, and the evidence must show no `SKIPPED` marker. The hosted-PostgreSQL run of the same suite is deferred with release (R7b) and has no recipe here.

`s3-port-suite` (surface library, planned) runs the generic Object Store port suite against compose MinIO. Gap: the signing vectors and `MemoryStore` cannot show multipart settlement, abort, or credential handling against a real S3-compatible server. The doctor uses MinIO's liveness endpoint because the image has no compose healthcheck; the owning work adds the bucket creation step (ADR-014).

`onboarding-walkthrough` (planned) is the CAP-060 proof (R13): a fresh agent in a clean container follows `docs/` verbatim against a sample PostgreSQL stack, with the steps, deviations, and wall-clock in the evidence manifest. Gap: nothing else shows the 30-minute path from a reader's point of view. No human timed run is planned.

The CLI command tree needs no recipe. `cargo test -p gpui-admin-cli cli::tree` drives the binary.

The Provider library surface needs no recipe beyond `postgres-conformance`. The conformance suite is the interface check.

Typed builder, schema snapshot, workspace layout, Drafts file format, presentation, and connectivity have no recipe of their own. Their checks are contract tests, goldens, or a schema round-trip that drive those artifacts directly; the visible parts (zone labels, the Draft restore, the connectivity indicator) are observations of `feature-example-window` runs.

## Infrastructure and distribution

Moved here from `stack.md` (the bill of materials and ADRs hold the pins and the decisions):

- **First-party Provider (P0, CAP-047):** the PostgreSQL Provider (ADR-012), verified by the Conformance Suite against the compose PostgreSQL on the Linux lane; the hosted-PostgreSQL run is deferred with release (R7b).
- **Object Store (P0, CAP-049):** the opt-in S3-compatible implementation `gpui-admin-object-store-s3` (ADR-014) behind the port at `crates/gpui-admin-core/src/provider/object_store.rs` (`tech-spec/contracts/object_store.md`), exercised against the compose MinIO on the Linux lane.
- **CI:** GitHub Actions on `ubuntu-latest` and `macos-latest` (NFC-40: P0 platforms only; the Windows lane is P1). Jobs: fmt-check, clippy `-D warnings`, build, and test, with the compose stack required on Linux and the informational registry-resolution lane.
- **Showcase backend:** repo-contained `docker compose` — PostgreSQL 17.7 (databases `showcase` and, planned, `billing`), PostgREST 13.0.7 as the OpenAPI introspection source, and Chainguard MinIO by digest (ADR-008 as amended). Reproducible on any contributor machine; a hosted demo instance is a later, separate concern.
- **Release:** `release-plz` for versioning and publishing the crate family; `Cargo.lock` is committed at the workspace root. Release automation is outside the demo-complete horizon (R5).
- **License:** `MIT` (operator decision, 2026-07-10; supersedes the earlier `MIT OR Apache-2.0`). MIT is compatible with the Apache-2.0-licensed substrate.

Pins were verified against crates.io and upstream source on 2026-07-09; substrate sourcing was re-decided on 2026-08-21 and revised on 2026-12-10 (ADR-011: family frozen together; the current freeze is all-registry, `gpui-pre` 0.3.16 with `gpui-component` 0.13.0). The scalar baseline was checked against crates.io and `Cargo.lock` on 2026-12-10 (`uuid` 1.23.4 then, 1.29.3 after the 2026-12-10 dependency refresh; `time` 0.3.55, `rust_decimal` 1.43.0). The 2026-12-10 TechSpec pass added rows for the crates ADR-012 to ADR-016 adopt, at the versions `Cargo.lock` locks, and `deadpool-postgres` 0.15.0 as an assumed row until the Provider crate locks it. The ICU4X family (CAP-015) and `keyring` (CAP-053) serve P1 capabilities that no planned ticket owns, so they are not bill-of-materials rows; the ticket that adopts each adds its row with the locked version (D-Q3). The versions `stack.yaml` records for the substrate family are the ones `Cargo.lock` locks.

## Coding Standards

- **Formatting:** rustfmt defaults, checked in CI. No custom rustfmt.toml unless a rule earns an ADR.
- **Linting:** workspace-level `[workspace.lints]`: clippy `all` + `pedantic` (curated allows), `-D warnings` in CI. Library crates additionally deny `clippy::unwrap_used`, `clippy::expect_used` (structured errors only); binaries/tests exempt.
- **Unsafe:** `#![forbid(unsafe_code)]` in every crate. No exceptions at v0.x. Tests inject zones and paths instead of mutating the process environment, which edition 2024 makes unsafe.
- **Public API docs:** `#![deny(missing_docs)]` in `gpui-admin`, `gpui-admin-core`, `gpui-admin-conformance`, and the composition module — the surfaces Adopters and Contributors read.
- **Errors:** the taxonomy in `crates/gpui-admin-core/src/provider` (shape in `tech-spec/contracts/provider.md`, plus `object_store.rs` for R10) is the only error currency crossing crate boundaries; `anyhow` confined to binaries.
- **Credentials (S1):** credentials reach the framework only as values the Adopter's code passes in, as core `Secret<T>` once it lands (ADR-016). Library code never reads environment variables, `.pgpass`, AWS profiles, or instance metadata for them, never persists them, and redacts them in every `Debug`, `Display`, error chain, and span. Drafts and layouts cannot represent them by type.
- **Local state at rest (S2):** Drafts live under the per-user local data directory, `0700` directories and `0600` files on Unix, plaintext, deleted on save or discard (ADR-015). Layouts live under the config directory (ADR-010).
- **CLI dependencies:** the CLI reads API descriptions with its order-preserving JSON reader (`introspect/openapi/json.rs`) and `yaml-rust2` (`hashlink::LinkedHashMap`) so JSON and YAML inputs emit byte-identical Snapshots, and uses pure-Rust `rustls` (`ureq` for HTTPS OpenAPI specs, `tokio-postgres-rustls` for PostgreSQL TLS, normalizing libpq `sslmode` values onto `postgres::Config`) with no system OpenSSL. `gpui-admin scaffold` (`crates/gpui-admin-cli/src/scaffold/`) emits `prettyplease`-formatted declarations with explicit inferred defaults (CAP-003) and exit-4 overwrite refusal; `gpui-admin check` (`crates/gpui-admin-cli/src/cmd/check.rs`) shares the AST drift engine with the macros, today by including `crates/gpui-admin-macros/src/drift.rs` through `#[path]`, which `cargo package` cannot include, and after R17 through the `gpui-admin-drift` crate.
- **Naming discipline:** code identifiers follow `.constitution/product/glossary.yaml` (Vocabulary Drift Rule): `Provider`, `Replica`, `PendingChange`, `Snapshot`, `Scaffold`, `Workspace`, `Panel` — never the prohibited synonyms.

### Implemented subsystem patterns

Adopted from reconciled waves (reports `2026-12-10-reconciliation-3.yaml`, `-4.yaml`, and `-5.yaml`). Each was checked against the code at `507bf7e` before it was recorded here.

- **Dedicated runtime thread (EPIC-H).** `ReqwestHttpClient` creates and drops its current-thread Tokio runtime only on a dedicated `gpui-admin-http` OS thread; shutdown or the last drop signals the thread to leave `block_on`, runs `Runtime::shutdown_timeout` with a bounded deadline (default 2 s), and joins it, skipping the join only when called from that thread (`crates/gpui-admin-core/src/provider/http.rs`, private `RuntimeThread`). ADR-014 makes this the public `provider::DedicatedRuntime` that the PostgreSQL Provider and the S3 Object Store also run on; the discipline does not change.
- **Transport retry classification (EPIC-H).** `HttpClient::send` wraps transport failures as `DataError::Transport { retryable, source }` inside `anyhow::Error`, and `into_data_error` recovers it. Timeouts, connect, body, and request-send failures are retryable; builder, redirect, decode, and post-shutdown failures are not. `DataError::is_retryable` answers true only for a retryable transport failure on a read; `MutationError::is_retryable` is therefore never true for a transport failure, and core never retries a write (`provider/error.rs`).
- **Rustls provider installation (EPIC-H).** `ensure_rustls_crypto_provider` installs `rustls::crypto::ring::default_provider()` once before building a `reqwest` client, matching the workspace's `rustls-no-provider` plus `ring` pin; new rustls consumers build their `ClientConfig` with `builder_with_provider(ring)` and do not depend on the process-wide default (ADR-012).
- **Header and URI redaction (EPIC-H, RSK-10).** `is_secret_header` classifies authorization, cookie, API-key, and any name containing secret, token, password, or credential; `RedactedHeaders` prints those as `[REDACTED]`, and `redact_uri` strips URL userinfo and secret-looking query parameters before anything reaches a span.
- **Undo Window logical clock (EPIC-M).** `MutationCoordinator::new(undo_window)` and `advance(delta)` take a caller-supplied `Duration`, so headless tests are deterministic without timers while GPUI callers pass elapsed wall time; `DEFAULT_UNDO_WINDOW` is 5 s (`crates/gpui-admin-core/src/mutation/mod.rs`).
- **`FieldMachine` and `FormSubmitError` (EPIC-M).** Parse is separated from rules so rule and Backend errors keep both raw input and the last parsed value; `FormSubmitError<R>` implements `Clone`, `Debug`, `PartialEq`, and `Eq` by hand so a Resource needs no `Debug` bound (`crates/gpui-admin-ui/src/form/`, `tech-spec/contracts/form-input-catalog.md`).
- **`FieldValue` and `FilterValue` mapping (EPIC-R).** `FieldValue` mirrors every scalar variant of `FilterValue` except `List`, with a lossless `From<FieldValue> for FilterValue` and a fallible `TryFrom<FilterValue> for FieldValue` (`crates/gpui-admin-core/src/resource/value.rs`).
- **`DEFAULT_PROVIDER_BINDING` (EPIC-R).** A declaration without `provider()` binds to `"default"` (`resource/builder.rs`), matching the Snapshot banner's default binding.
- **`ErasedField` Relation verification (EPIC-R).** Relation targets and their key Fields are stored as `ErasedField`, constructible only from a `FieldIdent`; `RegistrationSet::validate` and `assert_valid` verify them, accept cross-binding Relations with the `UNVERIFIED` marker, and reject swapped many-to-many junction keys (`resource/relation.rs`, `resource/registration.rs`).
- **`QueryEntry` range spans, `RecordSlot`, and the per-id overlay map (EPIC-M, EPIC-D).** A query entry tracks in-flight range spans (`RangeSet`) and cursor tokens separately and installs `RecordSlot<R>` (`Result<Arc<R::Record>, DriftError>`) into the store before observers run; the store keeps optimistic overlays in a separate per-id map read over the canonical slots, so rollback is subtraction (`crates/gpui-admin-core/src/replica/`, `tech-spec/contracts/replica-entry.md`).
- **Boot-assertion contract (EPIC-F).** `check_boot_registrations` returns every `BootAssertionError` (empty or duplicate resource key, missing Relation target, duplicate panel kind, Snapshot format, `FieldSet` width) in deterministic `BTreeMap` and `BTreeSet` order; `assert_boot_registrations` panics with all of them. The composition API calls the non-panicking form and folds the errors into `BootError` (ADR-016).
- **Windowed list & dock persistence (EPIC-C, `74fb937`):** `WindowedTableModel` and `ReplicaTableDelegate` bind `gpui-component` `TableDelegate` to `QueryEntry::total()` and `Replica::plan_demand` with bounded `MemoizedWindow`, immediate `CellView::Placeholder` rows, and single-row `DriftError` containment. `LayoutStore` persists `WorkspaceLayoutFile` atomically (temp file + `sync_all` + rename, schema-checked via `schemars`), backs up unknown `format_version` envelopes to `.bak-vN`, and restores unknown `panel_kind` leaves as inert `PlaceholderPanel`s. `SPK-GA-C005` measured 10M-row random-access windowing at 16–23 µs p99 and confirmed GO without triggering RSK-03 sequential-frontier fallback.
- **Replica & Mutation Core (EPIC-D, `1c65227`):** `RecordStore` lives in `replica::store` (re-exported from `replica::entry` and `replica`), preserving EPIC-M signatures while adding `RangeSet` dedup, monotonic `Generation` counters with drop-to-cancel handles, `MemoizedView` in-place patching, and per-frame coalescing. `OverlayStack`, `ProvisionalBand`, `PerRecordFifo`, and settlement routing enforce subtraction-only rollback and strict per-record FIFO dispatch. `FieldSet` invalidation patches display-only changes in place with coarse fallback; `FreshnessTracker` uses RAII `ObservationGuard` and suspend-safe wall-clock revalidation; `FeedReconciler` absorbs duplicate/reordered events via bare LWW and marks warm observed queries stale on reconnect.
- **Derivation, drift, & boot assertions (EPIC-F, `d9ee483`):** Token-only `#[snapshot]` and `#[resource_snapshot]` derive `Create<Record>` (excluding `server_owned` fields, honoring `#[serde(rename)]`), `<Record>Field::ALL`, `FieldIdent`, `Resource`, the 128-field `FieldSet` width assertion, `DERIVED_META`, and `DerivedResource` without filesystem reads at expansion time. One shared AST-only drift engine (`crates/gpui-admin-macros/src/drift.rs`, moving to `gpui-admin-drift` under R17) powers both `#[check_drift]` compile-fail UI fixtures and offline `gpui-admin check` (exit 3, JSON/human), covering removed fields, nullability contradictions, string and turbofish `belongs_to::<Target>` relation targets, vanished projection fields, and nested or missing `SNAPSHOT_FORMAT` markers. `SPK-GA-F006` measured a 200-resource (2,400-field) Snapshot at 0.24 s split-crate vs 3.87 s monolithic single-declaration rebuild (both under NFC-10's 30 s budget), recommending a split schema crate for large adopters (the onboarding guide carries that advice) and defining the trend metrics `derivation_incremental_check_ms_200_resources` and `derivation_cold_check_ms_200_resources`, which the showcase work records as a local benchmark.

### Testing expectations

- R2/R3 state machines: deterministic `#[gpui::test]` suites with scripted Providers and simulated time; the interleaving cases from RSK-01 (settlement × feed × invalidation) each get named tests.
- Both introspection frontends run against **one shared fixture corpus** with `insta` golden Snapshots (RSK-04); Scaffolder output is golden-tested the same way. The showcase schema growth (R9) and Snapshot format 3 re-baseline the equivalence fixtures in the same change.
- The Conformance Suite is executable documentation: every Provider-contract obligation exists as a suite check before or with the code implementing it (RSK-07 atomicity), including the X3 obligations (null ordering, drifted rows).
- Every first-party adapter passes its public suite against compose on the Linux lane with skips forbidden.
- Perf meters from constraints run as local benchmarks on the showcase path: windowed scroll at envelope scale (NFC-01) and incremental-build timing (NFC-10), recorded as evidence.

### Observability hooks

- Every Operator-initiated action opens a `tracing` span (`action.*`) whose id propagates through Gateway requests (`provider.*`), overlay transitions (`mutation.*`), and install/invalidate events (`replica.*`) — the R8 correlation contract. Span/field names are stable API for the diagnostics panel.
- No `println!`/`eprintln!` in library code; `tracing` macros only. Secret-classified values are redacted at the Gateway boundary by construction (RSK-10): the HTTP adapter's header and URI redaction, the PostgreSQL Provider's identifier-and-placeholder-only SQL text, and `Secret<T>`.
- Object Store orphans (cleanup failure, abort failure, lost Record acknowledgement) are reported as structured `tracing::warn!` events naming the key, operation, and sanitized outcome; a crash-time sweep is a BND-14 obligation outside the P0 horizon.

### Migration & compatibility rules

- Provider contract, builder surface, or composition API change → paired Conformance/golden-test change + release-note migration entry (Compatibility Policy §3).
- Snapshot format change → format-marker bump + CLI/derivation cross-check error message (Policy §4). Format 3 is decided (`tech-spec/data-models/schema-snapshot.md`).
- Layout persistence change → version bump + migration in the R9 loader; restoration never fails (Policy §5, RSK-08). Format 2 is decided (`tech-spec/data-models/workspace-layout.md`).
- Drafts format change → `format_version` bump + in-loader migration; a newer version is left untouched, never overwritten (ADR-015).
