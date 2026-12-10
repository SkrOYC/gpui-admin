---
id: ADR-0006
status: accepted
date: 2026-07-09
certainty: assumed
assumption: "Accepted in the 2026-07-09 Stage 3 session (tech-spec changelog v0.1.0). The status line says Accepted and cites no interview file. reports/ has no 2026-07-09 interview record."
---
# ADR-006: Pagination as a Declared Capability Split

**Status:** Accepted.

## Context

An opaque cursor can only extend a sequence frontier; a virtualized table with a proportional scrollbar invites random jumps a cursor Backend structurally cannot serve, and cursor Backends often cannot count. Pretending one windowing model fits both is the overclaim this ADR forbids.

## Decision

Pagination mode is declared by the Provider (Capability):

- **RandomAccess (offset-capable):** true windowed access — the table's visible-range callback demands `[i..j]`; misses fetch windows; proportional scrolling with `total`.
- **SequentialCursor:** frontier loading via load-more semantics; no random jumps; `total: Option<usize>` treated as absent-able everywhere.

Both map onto verified substrate hooks (`visible_rows_changed` / `has_more`+`load_more` on the table delegate). `GetListResult.total` is `Option` in the contract for all Providers.

## Consequences

- Sequential Backends are first-class and honest, not degraded simulations (CAP-606 posture).
- The UI permanently maintains two list-loading paths (named cost in architecture `strategy.md`).
- The Conformance Suite tests each mode only when declared, and verifies the *absence* of undeclared capabilities is handled correctly.
