---
id: ADR-0003
status: accepted
date: 2026-07-09
certainty: assumed
assumption: "Accepted in the 2026-07-09 Stage 3 session. No 2026-07-09 interview file is in reports/. The 2026-08-21 annotation deferred the HttpClient source verdict to the substrate re-pin ticket; GA-P001 delivered it on 2026-12-10 (see the verdict annotation)."
---
# ADR-003: Provider Contract as `async fn` in Trait + Injected `HttpClient`

**Status:** Accepted.

## Context

R1's contract could return the substrate's `Task` type (coupling every Provider to the UI framework) or be plain async. Separately, Providers need HTTP; the substrate has a first-class abstraction (`gpui_http_client::HttpClient`, injected app-wide, with `FakeHttpClient` for tests — verified in source), but no published production implementation exists.

## Decision

- Provider methods are **`async fn` in the trait** (Rust 2024; Providers are always used generically through monomorphized bindings, so no dyn-dispatch cost or object-safety constraint applies).
- Providers receive an injected **`Arc<dyn HttpClient>`**; the Replica boundary wraps returned futures into substrate `Task`s via `cx.spawn`.
- We ship a thin **reqwest-backed `HttpClient` adapter** (`reqwest 0.13`) running on a dedicated tokio-runtime thread — the upstream pattern — inside `gpui-admin-core::provider`.

> **Annotation (2026-08-21 realign, ADR-011):** with the substrate family tracked at frozen git revs, the correct source for the injected `HttpClient` trait (registry mirror `gpui_http_client` vs zed-main's `http_client`/`reqwest_client`) is re-verified during the substrate re-pin ticket; any source migration amends this ADR and the conformance suite together (RSK-07).

> **Verdict (2026-12-10, GA-P001, ADR-011 revision):** the trait source is `gpui-pre-http-client =0.3.16`, zed-main's `http_client` republished for the `gpui-pre 0.3.16` snapshot the frozen substrate uses, with `FakeHttpClient` behind its `test-support` feature. It is consumed under the workspace key `gpui_http_client`, so `gpui_http_client::HttpClient` in the Provider contract and the conformance crate's dependency are unchanged and no contract amendment is needed. The registry `gpui_http_client` crate belongs to official standalone GPUI and does not interoperate with this snapshot. The in-house reqwest adapter decision stands.

## Consequences

- Providers are UI-framework-free: testable as plain async with `FakeHttpClient`, implementable by Contributors who never touch the substrate (CAP-1003).
- The Conformance Suite runs Providers without any UI runtime.
- We own ~100 lines of adapter and its runtime-lifecycle care (shutdown ordering documented — upstream notes the tokio-shutdown hazard).
- Non-HTTP Providers (e.g., in-process test backends) simply ignore the injected client — the contract is transport-agnostic; HTTP is a convenience, not an assumption.
