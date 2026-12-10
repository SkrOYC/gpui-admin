---
id: ADR-0007
status: accepted
date: 2026-07-09
certainty: assumed
assumption: "Accepted in the 2026-07-09 Stage 3 session (tech-spec changelog v0.1.0). The status line says Accepted and cites no interview file. reports/ has no 2026-07-09 interview record."
---
# ADR-007: Standalone `gpui-admin` Binary (Not a Cargo Subcommand)

**Status:** Accepted.

## Context

The toolchain (B1/B3) needs a CLI entry point. A cargo subcommand (`cargo admin …`) requires publishing a binary named `cargo-admin`, squatting the generic `admin` name in every Rust user's cargo namespace; `cargo gpui-admin …` avoids the squat but reads clumsily.

## Decision

A standalone binary: `[[bin]] name = "gpui-admin"` in the `gpui-admin-cli` crate, installed via `cargo install gpui-admin-cli` (or distributed binaries later). Command tree in `tech-spec/contracts/cli.md`, implemented at `crates/gpui-admin-cli/src/main.rs`.

## Consequences

- Clean invocation (`gpui-admin introspect postgres …`), no cargo-namespace pollution, and the CLI can grow non-cargo concerns (e.g., compose helpers for the showcase) without violating subcommand expectations.
- Cost: not discoverable via `cargo --list`; mitigated by README/getting-started prominence (the 30-minute path starts with this binary, CAP-1002).
