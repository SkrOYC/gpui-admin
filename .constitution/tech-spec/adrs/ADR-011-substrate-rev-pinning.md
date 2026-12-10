---
id: ADR-0011
status: accepted
date: 2026-08-21
supersedes:
  - ADR-0004
certainty: settled
evidence:
  kind: ruling
  ref: .constitution/reports/2026-08-21-interview-realign.md
  date: 2026-08-21
  note: "Substrate sourcing ruling: family-wide git tracking via dual-location manifests at lockfile-frozen revs. Supersedes ADR-0004. Revised 2026-12-10 by GA-P001 (see Revision): the family is frozen together, registry-sourced where a release carries the planned features."
---
# ADR-011: Substrate Family Frozen Together (Registry Releases, Dual-Location Git Only When Unreleased)

**Status:** Accepted (2026-08-21 realign), revised 2026-12-10 (GA-P001). **Supersedes ADR-004's registry-only/no-git-deps policy.**

## Context

ADR-004 pinned the substrate family (`gpui`, `gpui-component`, `gpui_http_client`) to exact crates.io versions on the grounds that registry-only builds are hermetic and reproducible, with "no git dependencies anywhere."

Live verification during the 2026-08-21 realign changed the facts on the ground:

1. **gpui-component's own `main` builds against zed-industries/zed via git** (`gpui`, `gpui_platform`, `gpui_macros` are git dependencies of its workspace). Mixing a registry-resolved `gpui 0.2.2` with a git-resolved `gpui-component` produces duplicate-source type conflicts that do not compile: family-wide git is the only coherent configuration.
2. **The features this product plans against exist only on unreleased main.** `DataTable`, cell selection, Tab navigation, and `DoubleClickedCell` landed 2026-06-19; no published version contains them.
3. **The Cargo Book sanctions the hybrid**: dual-location dependencies (`version` + `git`) resolve from git locally while publishes reference the registry version. crates.io rejects git-only dependencies (except dev-dependencies), so pure-git manifests would break publishing entirely.

Operator ruling: track git instead of crates — matching upstream's own practice ("just like gpui directly is recommended at this stage").

## Decision

1. **The family is frozen together as one coherent set.** Each member is exact-pinned to a registry release when one carries what the product plans against; a member whose needed capability is unreleased is dual-location declared (fallback registry `version` plus `git` at a 40-hex `rev`), and then every member sharing its engine follows it to git. The family is the GPUI engine (`gpui`, its platform, macros, and HTTP-client crates) plus `gpui-component` and `gpui-base`, and any sibling the upstream restructure adds. *(Revised 2026-12-10; the original rule was family-wide git tracking.)*
2. **Rev-freeze discipline replaces version-pairing:** revs move only via a deliberate bump PR that refreezes the whole family together and re-exercises the two integration seams (windowed table binding, dock persistence) plus the substrate-seam test suite.
3. **Publish gate:** `cargo publish` runs only when upstream registry releases satisfy the declared fallback versions, after a CI lane verifies the workspace resolves and compiles from the registry alone (what downstream consumers will get).
4. **Hermeticity preserved:** NFC-11 remains satisfied via the committed `Cargo.lock` (rev-pinned) plus `cargo vendor` for air-gapped builds.
5. **HttpClient source (verdict GA-P001):** the injected trait is the engine's own HTTP-client crate in the frozen set, consumed under the workspace key `gpui_http_client` (ADR-003 annotation).

## Consequences

- DataTable/cell-selection/Tab-nav capabilities arrive immediately; specs naming them become true as-written.
- Churn surface widens to zed-main, bounded by rev-freezing (RSK-02 mitigation updated accordingly).
- The first meaningful publish waits for upstream releases satisfying our fallback versions; until then crates.io placeholders remain placeholders.
- Vendor tooling (`cargo vendor`, lockfile audits) becomes load-bearing infrastructure; CI must fail on any manifest adding an unfrozen git reference outside the family policy.

## Revision (2026-12-10, GA-P001)

The re-pin found the facts behind Context items 1 and 2 changed:

- **Every needed widget is now published.** `gpui-component 0.13.0` (with `gpui-base 0.13.0`) ships `DataTable`, cell selection, Tab navigation, `DockArea::dump`/`load` over `DockAreaState`, and `PanelRegistry`. GA-P001 type-checked both integration seams (windowed table binding, dock persistence) against it.
- **No git rev of the next lineage is consumable.** gpui-kit `main` (`a0b3f49`, 2026-12-10) has moved to official standalone GPUI 0.3.0, but Cargo refuses to load its workspace: `crates/component-macros` declares a dev-dependency `gpui` with `default-features = false` against a workspace entry with default features, a hard error under edition 2024. No gpui-component release targets official GPUI yet.
- **The release lineage needs a newer toolchain.** `gpui-component 0.13.0` builds on `gpui-pre 0.3.16`, the snapshot of zed@344bcda, whose toolchain is Rust 1.100.0; `gpui-pre-macros 0.3.16` calls `str::trim_prefix`, stable since 1.100.0.

**Current freeze (all-registry):** `gpui = { package = "gpui-pre", version = "=0.3.16" }`, `gpui_platform = { package = "gpui-pre-platform", version = "=0.3.16", features = ["x11", "wayland"] }`, `gpui_http_client = { package = "gpui-pre-http-client", version = "=0.3.16" }`, and `gpui-component = "=0.13.0"`, with `gpui-base 0.13.0` and `gpui-pre-macros 0.3.16` frozen in `Cargo.lock`. The toolchain moved to Rust 1.100.0 with it. No member needs a git location, so the registry-resolution lane resolves the same set.

**HttpClient verdict:** `gpui-pre-http-client` is zed-main's `http_client` republished for this snapshot and is the trait the pinned `App` uses. The registry `gpui_http_client` crate belongs to the official standalone GPUI lineage and does not interoperate with `gpui-pre`. The dependency key keeps the name `gpui_http_client`, so the Provider contract and conformance paths are unchanged. `gpui-pre-reqwest-client 0.3.16` exists; ADR-003's thin in-house adapter stands until the Provider epic chooses otherwise.

**Next refreeze trigger:** the first `gpui-component` release built on official standalone GPUI, which moves the whole engine family, the toolchain if required, and both seams in one PR.
