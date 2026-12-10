---
id: ADR-0001
status: accepted
date: 2026-07-09
certainty: assumed
assumption: "Accepted in the 2026-07-09 Stage 3 session (tech-spec changelog v0.1.0). The status line says Accepted and cites no interview file. reports/ has no 2026-07-09 interview record, so this stays assumed rather than settled by a ruling."
---
# ADR-001: Schema Snapshot as a Committed Rust Module

**Status:** Accepted.

## Context

The derivation engine (B4) needs schema truth at build time. Three mechanisms exist: a proc-macro reading a schema file at expansion time, a `build.rs` generation step, or an offline CLI emitting a committed source module.

## Decision

The CLI emits a **committed Rust module** (`schema.rs` per the format in `tech-spec/data-models/schema-snapshot.md`, written by `crates/gpui-admin-cli/src/snapshot/emit.rs`); the derivation macros operate purely on those tokens. Proc-macro filesystem reads are rejected (untracked I/O breaks cargo's incremental model and hermeticity); `build.rs` generation is rejected (invisible, non-reviewable, runs on every consumer machine).

This is the `sqlx`-offline / `prost` workflow: capture is explicit and online-once; the build is hermetic.

## Consequences

- Schema changes are reviewable diffs in version control (NFC-11/12 satisfied structurally); air-gapped builds work by construction.
- Cost: capture is a manual act after Backend migrations; staleness is caught by the drift build-failure, not by magic freshness.
- The Snapshot format becomes a public compatibility surface (Compatibility Policy §4).
