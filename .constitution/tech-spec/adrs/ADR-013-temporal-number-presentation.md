---
id: ADR-0013
status: accepted
date: 2026-12-10
certainty: settled
evidence:
  kind: ruling
  ref: .constitution/reports/2026-12-10-interview-techspec.md
  date: 2026-12-10
  note: "Ruling T2 accepts the A2 synthesis."
---
# ADR-013: Temporal and Number Presentation through `gpui-admin-core::present`

**Status:** Accepted (TechSpec interview 2026-12-10, ruling T2).

## Context

CAP-011 requires type-faithful temporal rendering: absolute instants in the Operator's machine zone by default, Adopter-declared per-Projection overrides, and naive timestamps, dates, and times shown verbatim with their undeclared-zone nature marked at entry. CAP-027 requires exact decimals that never pass through binary floats. The scalar baseline is `time` and `rust_decimal`, neither of which carries an IANA zone database. ICU4X left the bill of materials in v0.4.0 because no P0 capability needs a locale; CAP-015 (locale-aware formatting) is P1. Drafts and Deep Links need the same canonical value text as forms.

## Decision

- **Zone engine.** `jiff` 1.1.1 with feature `tzdb-bundle-always`, a private dependency of `gpui-admin-core`. The system zoneinfo is preferred and the bundled IANA database is the fallback (jiff's default order). jiff never appears in a public signature; `time` and `rust_decimal` stay the only public scalar types.
- **Placement.** A pure, headless module `crates/gpui-admin-core/src/present/` with no `gpui` dependency, so Drafts (ADR-015), Deep Links, and forms share one canonical text. `gpui-admin-ui` calls it from the list delegate's cell formatting and from `FieldMachine` parsers.
- **Declaration.** A zone override is declared on `Projection` (`in_zone(DisplayZone)`), defaulting to the machine zone, so List, Show, and form Projections all take it and `show()` keeps its signature. An unknown declared zone name fails at boot as a new boot-assertion variant.
- **Rendering.** Aware instants always print their offset and carry the zone label, so two instants inside a DST fold never print the same text. Naive timestamps, dates, and times are built from their `time` components and never touch a zone. Decimals print `Decimal::to_string()`, which keeps scale. `parse(format(v)) == v` holds for every kind, so an untouched field never changes its value.
- **Input.** Aware input with an explicit offset or `Z` is exact; local input resolves in the Projection's zone; a time in a DST gap is rejected; a time in a fold requires an explicit offset choice (jiff's automatic "compatible" pick is not used). Naive input rejects an offset. Decimal input uses `Decimal::from_str_exact` over the grammar `-?\d+(\.\d+)?`, rejecting exponents, grouping, and overflow; no float path exists. Excess scale against a captured column scale is rejected once Snapshot format 3 records it.
- **Failure.** An unresolvable machine zone renders in UTC labelled "UTC (machine zone unavailable)" with one warning; formatting is total and never panics.
- **Seam.** One internal presentation policy, `Canonical` at P0, that CAP-015 extends with a locale policy without changing call sites. Locale data selection is that ticket's decision.

The module surface is recorded in `tech-spec/contracts/presentation.md`; the Projection override amends `tech-spec/contracts/resource_builder.md`.

## Alternatives considered

Two independent designs were obtained (Claude Opus and OpenAI Codex `gpt-6.2-astra`; verbatim in the appendix of `reports/2026-12-10-interview-techspec.md`, sections "A2 — temporal and number presentation"). They converged independently on jiff 1.1.1 with the bundled database, public `time` and `rust_decimal` only, the Projection override defaulting to the machine zone, offset-always aware rendering, zone-free naive kinds, gap rejection with an explicit fold choice, exact decimal input through `from_str_exact`, one seam for CAP-015, and boot failure for an unknown zone.

- **Opus design (base).** Placement in `gpui-admin-core::present`, pure and headless, because Drafts and Deep Links need the same canonical text; system zoneinfo preferred with the bundle as fallback.
- **Codex design.** Placed the context in `gpui-admin-ui::presentation` and re-resolved named zones against the bundle only. Not picked: a UI placement keeps the canonical text away from core's Deep Link parser, and bundle-only resolution ignores newer system rules where they exist.
- **Rejected by both:** ICU4X now (no P0 locale need; stays a CAP-015 candidate), `time` alone (no IANA database), `chrono` with `chrono-tz` (a second date-time stack), system zoneinfo only (fails NFC-41 on minimal images, measured), and replacing public scalars with jiff types (forces Snapshot and Provider migrations for a display concern).

External and measured facts (Opus probe at `~/.cache/gpui-admin/a2-jiff-probe/`, 2026-12-10; jiff 1.1.1 crate source and https://docs.rs/jiff/1.1.1/jiff/tz/struct.TimeZone.html): jiff 1.1.1 is already compiled through `gpui-base` and `gpui-component` 0.13.0; the bundle adds about 258 KB stripped; boot zone resolution took 0.08 to 10 ms; about 180 ns per formatted aware cell; with zoneinfo hidden only the bundled build resolved zones.

## Consequences

These consequences are assumed until the `present` module and its feature example run on both P0 lanes.

- No second date-time stack enters the graph, and jiff stays swappable because no public type names it. A later substrate refreeze that moves `gpui-base` to another jiff major costs a duplicate crate only; `cargo tree -d` joins the refreeze checklist.
- The bundled database ages; it matters only where no system zoneinfo exists.
- Whether the substrate date picker can host the two-choice fold prompt is unverified; the forms work settles it with a prototype.
- An application-wide zone default beyond per-Projection overrides is not decided; the PRD names only per-Projection.
