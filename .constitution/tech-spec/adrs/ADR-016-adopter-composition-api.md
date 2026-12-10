---
id: ADR-0016
status: accepted
date: 2026-12-10
certainty: settled
evidence:
  kind: ruling
  ref: .constitution/reports/2026-12-10-interview-techspec.md
  date: 2026-12-10
  note: "Ruling T2 accepts the A5 synthesis; ruling S1 sets credential intake."
---
# ADR-016: Adopter Composition API as an Owned Builder in `gpui-admin-ui::app`

**Status:** Accepted (TechSpec interview 2026-12-10, rulings T2 and S1).

## Context

An Adopter today has no entry point: the facade `crates/gpui-admin/src/lib.rs` is documentation only, and the showcase tracer wires the substrate by hand. CAP-060 needs a working admin in under 30 minutes; CAP-048 and R19 need several Provider Bindings, each with its own Snapshot namespace; CAP-031 needs boot assertions before any window opens. `DataProvider` is generic per method and never `dyn` (ADR-003), so bindings cannot be erased behind a string map.

## Decision

- **Shape.** An owned, value-typed builder: `AdminApp::builder(identity)` with chained configuration, `build()` that performs no I/O and returns every issue together, and `run()` that owns the GPUI event loop. Configuration types are `#[non_exhaustive]` so P1 additions (session, permissions, custom actions) are additive.
- **Placement.** The builder lives in `crates/gpui-admin-ui/src/app/`, beside the shell it mounts; the facade `gpui-admin` re-exports it and stays re-exports only. No new crates.
- **Typed bindings.** The derivation macros emit a Snapshot-namespace marker type per Snapshot, and a Resource can only be bound inside the binding of its own namespace, so binding a Resource to the wrong Provider fails to compile. Bindings chain plainly: `Binding::new(namespace, provider).resource(decl)`. Inside a binding the Provider and Resource types are known, so `(R, P)` is monomorphized there and erased into a private per-Resource runtime.
- **The `.provider("...")` string** on a Resource declaration stays and is verified against the namespace at boot; whether to remove it is decided before 0.1.0.
- **Build.** `build()` runs every existing check (`ResourceDecl::validate`, `RegistrationSet::validate`, `registry::assert::check_boot_registrations`) plus composition checks: a namespace bound twice, a provider string disagreeing with its namespace, an invalid application id, a deep-link scheme that violates RFC 3986 or is reserved, a sidebar entry that is unregistered or listed twice, an unknown declared display zone (ADR-013), zero Resources, and an unresolvable platform state directory. It never panics and reports all issues in deterministic order.
- **Run.** `run()` sets the application id and window title, initializes the substrate, registers panel factories, restores the Workspace from local state, and only then lets visible Panels demand data. Replicas and mutation coordinators are created lazily when a Panel mounts. On quit it saves the layout and flushes Drafts. The framework reads no environment variable of its own.
- **Sidebar.** Lenient: Resources not placed in a declared section appear in a default section.
- **Secrets.** `gpui-admin-core` gains a redacting `Secret<T>` built on `zeroize`: `Debug` and `Display` print `[REDACTED]`, the value is zeroized on drop and read through an explicit accessor. Both adapters (ADR-012, ADR-014) take credentials as `Secret` values.
- **Local state.** Layout and Draft locations are chosen in code (platform directories, an explicit directory, or memory for tests).
- **Scaffold (cross-cutting X4).** The scaffold emits Undo Window inheritance instead of an explicit five-second override on every Resource, so an application-wide default applies; emitted Snapshots reference scalar and serde types through the facade, so Adopters need no extra dependencies.

The surface is recorded in `tech-spec/contracts/composition.md`.

## Alternatives considered

Two independent designs were obtained (Claude Opus and OpenAI Codex `gpt-6.2-astra`; verbatim in the appendix of `reports/2026-12-10-interview-techspec.md`, sections "A5 — Adopter composition API"). They converged independently on an owned value-typed builder, a namespace marker emitted by the macros so wrong bindings fail to compile, an I/O-free `build()` that reports every issue, a `run()` that owns the event loop and restores the Workspace before data, local-state locations chosen in code, `#[non_exhaustive]` growth to P1, and no new crates.

- **Opus design (base).** Placement in `gpui-admin-ui::app` with the facade as re-exports only, because the guidelines define the facade that way; `Secret<T>` on `zeroize` in core, shared by both adapters. Its scoped-closure binding syntax was not picked.
- **Codex design (grafts).** Plain chaining such as `Binding::new(...).resource(...)`; a lenient sidebar with a default section, which eases the 30-minute path. Its placement of the builder in the facade crate was not picked.
- **Rejected by both:** a trait-based application definition (heterogeneous bindings need one associated type each; defaulted trait items are possibly-breaking), an `admin_app!` macro (ADR-002 keeps macros for derivation), string-keyed `dyn DataProvider` lookup (contradicts ADR-003), automatic discovery or a configuration file (another authority for routing and credentials, NFC-32).

External facts pinned by the designs (checked 2026-12-10): Cargo SemVer compatibility guide (https://doc.rust-lang.org/cargo/reference/semver.html); `zeroize` 1.9.2 (Apache-2.0 OR MIT, MSRV 1.85, already locked); gpui-pre 0.3.16 `Application::run`, `set_app_identity`, `on_app_quit`, `WindowOptions.app_id`, and `Window::on_next_frame` in the locked source.

## Consequences

These consequences are assumed until the composition tests and a two-binding showcase run.

- The composition surface joins the Provider contract and the builder as compatibility-critical (Compatibility Policy section 3); any break ships with a migration note and an updated starter fixture.
- Derived panel kinds `list:<key>`, `show:<key>`, `edit:<key>`, and `create:<key>` become part of the persisted layout contract.
- Monomorphizing `(R, P)` per Resource adds to NFC-10's incremental rebuild; the 200-Resource fixture from SPK-GA-F006 measures it.
- The macros' default core path moves to a hidden facade module, which the workspace's own users override; the macro UI tests settle that change.
- The CLI `check` reads one Snapshot today; a second binding's Snapshot needs a per-binding invocation (`tech-spec/contracts/cli.md`).
