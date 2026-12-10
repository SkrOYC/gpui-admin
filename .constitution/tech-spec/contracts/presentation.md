# Presentation module — pinned entities

Companion to `presentation.meta.yaml`. Decision: ADR-013. The module is `crates/gpui-admin-core/src/present/`, pure and headless (no `gpui` dependency). jiff 1.1.1 is its private zone engine and never appears in a public signature; `time` and `rust_decimal` stay the public scalars.

## Entities

- **`DisplayZone`.** `#[non_exhaustive]`: `Machine` (default) or `Named(&'static str)` (an IANA name; `"UTC"` allowed). Declared on `Projection` (`resource_builder.md`).
- **`PresentationContext`.** Built once at boot before the first window: resolves the machine zone and every declared named zone, and holds the presentation policy and a generation counter. `format(value, zone)` is total; `parse(kind, raw, zone)` returns the typed value or a `ParseIssue`. A machine-zone refresh on window activation bumps the generation so memoized windows rebuild.
- **`PresentationPolicy`.** `#[non_exhaustive]`; `Canonical` at P0. CAP-015 adds a locale policy behind the same seam.
- **`ParseIssue`.** Syntax, nonexistent local time (DST gap), ambiguous local time (DST fold, carrying both offsets), offset on a naive value, inexact decimal (overflow, underflow, or excess scale).
- **Canonical value text.** The policy-independent text Drafts and Deep Links store: RFC 9557 for aware instants (offset plus bracketed zone), ISO 8601 for dates, times, and naive timestamps, and the decimal string with its scale.

## Rendering under `Canonical`

| Kind | Text | Marking |
| :--- | :--- | :--- |
| TimestampAware | `2026-11-30 01:53:20.123456 +01:00` in the Projection's zone; offset always shown | Header or label carries the zone label; tooltip gives the RFC 9557 form |
| TimestampNaive | `2026-11-30 01:53:20`, fraction only when non-zero, from components | Entry shows a "zone not recorded" hint (CAP-011) |
| Date | `2026-11-30` | None |
| Time | `01:53:20`, fraction only when non-zero | None |
| Decimal | `Decimal::to_string()`, keeping scale (`10.50` stays `10.50`) | None |
| I32, I64, F64 | Plain text; `F64` in Rust's shortest round-trip form | None |

## Invariants

1. `parse(format(v)) == v` for every kind; an untouched form field never changes its value or produces a patch entry.
2. Naive timestamps, dates, and times never touch a zone.
3. Aware input with an explicit offset or `Z` is exact; local input resolves in the Projection's zone; a gap is rejected; a fold requires the Operator's explicit offset choice.
4. Decimal input grammar is `-?\d+(\.\d+)?`, parsed with `Decimal::from_str_exact`; no float path exists. With Snapshot format 3, input beyond the column's captured scale or precision is rejected.
5. An unresolvable machine zone renders UTC labelled "UTC (machine zone unavailable)" with one warning; an unknown declared zone is a boot issue (`BootAssertionError` gains an unknown-display-zone variant).
6. Formatting runs only over visible cells, inside the list's memoized window.
