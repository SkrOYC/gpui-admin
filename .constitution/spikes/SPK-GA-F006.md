# Spike Report: GA-F006 Incremental Build Budget at Envelope Scale

## Effort budget

- **Budget:** 2 points, the effort on ticket GA-F006. Research stops when the question is answered or the budget is spent, whichever comes first.
- **Spent:** 1.5 points. Both 200-resource derivation-boundary architectures (monolithic crate vs split `schema` + `app` workspace) were generated, compiled through the live `GA-F002` proc-macro engine (`#[gpui_admin_macros::snapshot]`), and timed across cold and incremental edits; nothing cut.

## 1. Context & Objective
- **Triggering upstream file/section:** `.constitution/architecture/risks.md` RSK-05; `.constitution/prd/constraints.md` NFC-10 (<30 s single-declaration incremental rebuild); `.constitution/tech-spec/guidelines.md` perf trend gates
- **Target:** Cold and incremental build times of a synthetic ~200-resource Snapshot + scaffold corpus through the derivation engine; identification of regeneration fan-out (does one declaration change rebuild one derivation unit or many); definition of the CI trend metric.

## 2. Codebase Baseline
- **Current State:**
  - `crates/gpui-admin-macros/src/snapshot.rs` (`GA-F002`) implements token-only `#[gpui_admin_macros::snapshot]` and `#[gpui_admin_macros::resource_snapshot]`, emitting `Create<Record>`, `<Record>Field::ALL`, `FieldIdent`, `Resource`, compile-time `FieldSet` width assertions, `DERIVED_META`, and `DerivedResource` without touching the filesystem.
  - Synthetic stress corpus (200 resources × 12 fields = **2,400 fields**, 200 relations, 612 KB committed format-2 `schema.rs`, plus 200 per-resource declaration modules under `src/admin/r1.rs..r200.rs`) compiled cleanly on `rustc 1.100.0 (0ef1bc386 2026-11-09)` on an 8-vCPU Intel Xeon Linux VM (warm workspace dependency cache).
- **Discovered Constraints:**
  1. **Crate-level proc-macro re-expansion fan-out:** In Rust, `rustc` expands proc-macros per crate compilation unit. When `#[gpui_admin_macros::snapshot]` lives in the same crate as the 200 Adopter-owned declaration modules (Architecture A), editing a single declaration file (`src/admin/r42.rs`) invalidates the crate's parse/expand phase and forces `syn` to re-parse and re-expand all 612 KB / 200 resources (`3.87 s` median incremental rebuild).
  2. **Zero fan-out across a crate boundary:** When the committed Snapshot lives in its own thin `<app>-schema` crate and declarations live in `<app>` (Architecture B), editing `src/admin/r42.rs` leaves `<app>-schema` completely cached in Cargo's fingerprint graph. Proc-macro expansion is skipped entirely, dropping single-declaration incremental rebuilds to **`0.24 s`** (**16.1× faster**).
  3. **Snapshot-regeneration cost is bounded (~10.6 s):** Re-running `gpui-admin introspect` and editing `schema.rs` re-expands all 200 resources in `10.60–11.13 s` regardless of crate layout — still well inside the 30 s budget and occurring only on schema migrations rather than every declaration edit.

## 3. Options & Trade-offs

### Measured Timings (200 resources, 2,400 fields, 612 KB Snapshot, `cargo check --offline`, `rustc 1.100.0`, 8-vCPU Xeon)

| Scenario | Architecture A: Monolithic Crate | Architecture B: Split Crate (`<app>-schema` + `<app>`) | Delta / Budget Headroom |
| --- | ---: | ---: | --- |
| **Cold `cargo check` (warm deps)** | `10,253 ms` (10.25 s) | `10,448 ms` (10.45 s) | +195 ms (+1.9%) |
| **Incremental: 1 declaration edit (run 1)** | `3,735 ms` | `240 ms` | **15.6× faster** |
| **Incremental: 1 declaration edit (run 2)** | `3,874 ms` | `239 ms` | **16.2× faster** |
| **Incremental: 1 declaration edit (run 3)** | `4,455 ms` | `247 ms` | **18.0× faster** |
| **Incremental median (1 declaration edit)** | **`3,874 ms` (3.87 s)** | **`240 ms` (0.24 s)** | **16.1× faster (0.8% of 30 s NFC-10 budget)** |
| **Incremental: 1 Snapshot edit** | `11,133 ms` (11.13 s) | `10,600 ms` (10.60 s) | -533 ms (-4.8%) |

### Derivation-Boundary Options

| Dimension | Option 1: Monolithic single crate (`src/schema.rs` + `src/admin/`) | Option 2: Recommended split-crate boundary (`<app>-schema` + `<app>`) | Option 3: Per-resource sub-crates (200 crates) |
| --- | --- | --- | --- |
| **1-decl incremental rebuild (200 res)** | `3.87 s` (meets <30 s, but scales linearly with total Snapshot size) | **`0.24 s`** (constant in Snapshot size; 125× under 30 s budget) | ~`0.25 s` (Cargo graph overhead dominates) |
| **Snapshot-edit rebuild (200 res)** | `11.13 s` | `10.60 s` | Faster for 1-table migration, slower cold |
| **Adopter ergonomics** | Zero extra crates for small apps (<50 resources) | One extra workspace member (`crates/schema`) for large apps (50–200+ resources) | Unacceptable Cargo workspace sprawl |
| **Macro architecture change needed?** | None (`#[snapshot]` works as-is) | None (`#[snapshot]` + `#[resource_snapshot]` already work across crate boundaries) | Requires codegen workspace orchestration |

### CI Trend Metric Definition

- **Metric name:** `derivation_incremental_check_ms_200_resources` (paired with `derivation_cold_check_ms_200_resources`).
- **Corpus:** Deterministic generator producing 200 format-2 resources × 12 fields (2,400 fields, 200 relations) + 200 declaration modules in both monolithic and split-crate layouts.
- **Measurement protocol:** Warm dependency cache once, run `cargo clean -p <synthetic>`, time cold `cargo check --offline`, then append a comment to `r42.rs` and record the median of 3 consecutive `cargo check --offline` runs.
- **Thresholds (against NFC-10 `<30 s` budget):**
  - **Split-crate incremental:** warn `> 2,000 ms`, fail `> 5,000 ms` (baseline `240 ms`).
  - **Monolithic incremental:** warn `> 10,000 ms`, fail `> 25,000 ms` (baseline `3,874 ms`; preserves 5 s headroom under NFC-10).
  - **Cold check (200 resources):** track trend only; warn on `> 25%` regression over rolling 10-commit median.

## 4. Execution Directives
- **Chosen Option:** **Option 2 as the documented envelope-scale boundary** (`<app>-schema` crate for `#[gpui_admin_macros::snapshot]` + `<app>` crate for Adopter declarations), while keeping **Option 1 (single crate)** supported out of the box for small/medium apps (`< 50` resources) since even a 200-resource monolithic crate builds incrementally in `3.87 s`.
- **Why it fits:**
  - Both layouts meet NFC-10 (`< 30 s`) today with wide margin (`0.24 s` split, `3.87 s` monolithic) and require **zero breaking changes** to `GA-F002`'s token-only proc-macro design.
  - Separating the committed Snapshot into its own thin crate eliminates 100% of proc-macro re-expansion fan-out during day-to-day declaration editing, keeping incremental rebuilds flat at ~`240 ms` even as schemas grow to 200+ resources.
  - `#[gpui_admin_macros::resource_snapshot]` already supports per-module opt-in if an Adopter wants to split an unusually large schema across multiple schema crates later.
- **Downstream Backlog Impact:**
  - **No breaking derivation rewrite required in Epic F or Epic G.**
  - **Documentation / onboarding follow-up (deferred Epic L / docs):** Document the `<app>-schema` workspace-crate split pattern in the Adopter onboarding guide for schemas exceeding ~50 resources.
  - **CI perf trend-gate ticket (deferred launch epic):** Add a scheduled / `workflow_dispatch` benchmark job recording `derivation_incremental_check_ms_200_resources` and `derivation_cold_check_ms_200_resources` against the thresholds defined in Section 3.
