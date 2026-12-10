---
id: ADR-0003
status: accepted
date: 2026-07-09
certainty: settled
evidence:
  kind: ruling
  ref: .constitution/reports/2026-12-10-interview-techspec.md
  date: 2026-12-10
  note: "The 2026-12-10 amendment (ruling T2, A1 and A3 syntheses) narrows the injected HttpClient to HTTP Providers and makes the dedicated runtime public. The original 2026-07-09 acceptance has no interview file in reports/; the decision as amended is the ruled one."
---
# ADR-003: Provider Contract as `async fn` in Trait + Injected `HttpClient` for HTTP Providers

**Status:** Accepted (2026-07-09); amended 2026-12-10 (TechSpec interview, ruling T2).

## Context

R1's contract could return the substrate's `Task` type (coupling every Provider to the UI framework) or be plain async. Separately, Providers need HTTP; the substrate has a first-class abstraction (`gpui_http_client::HttpClient`, injected app-wide, with `FakeHttpClient` for tests — verified in source), but no published production implementation exists.

## Decision

- Provider methods are **`async fn` in the trait** (Rust 2024; Providers are always used generically through monomorphized bindings, so no dyn-dispatch cost or object-safety constraint applies).
- **HTTP Providers** receive an injected **`Arc<dyn HttpClient>`**; the Replica boundary wraps returned futures into substrate `Task`s via `cx.spawn`. *(Amended 2026-12-10: the injection applies to HTTP Providers only.)*
- We ship a thin **reqwest-backed `HttpClient` adapter** (`reqwest 0.13`) running on a dedicated tokio-runtime thread — the upstream pattern — inside `gpui-admin-core::provider`.

> **Annotation (2026-08-21 realign, ADR-011):** with the substrate family tracked at frozen git revs, the correct source for the injected `HttpClient` trait (registry mirror `gpui_http_client` vs zed-main's `http_client`/`reqwest_client`) is re-verified during the substrate re-pin ticket; any source migration amends this ADR and the conformance suite together (RSK-07).

> **Verdict (2026-12-10, GA-P001, ADR-011 revision):** the trait source is `gpui-pre-http-client =0.3.16`, zed-main's `http_client` republished for the `gpui-pre 0.3.16` snapshot the frozen substrate uses, with `FakeHttpClient` behind its `test-support` feature. It is consumed under the workspace key `gpui_http_client`, so `gpui_http_client::HttpClient` in the Provider contract and the conformance crate's dependency are unchanged and no contract amendment is needed. The registry `gpui_http_client` crate belongs to official standalone GPUI and does not interoperate with this snapshot. The in-house reqwest adapter decision stands.

> **Amendment (2026-12-10, TechSpec interview, ruling T2; ADR-012 and ADR-014):** the injected `HttpClient` applies to HTTP Providers only. A Provider that speaks another protocol, such as the first-party PostgreSQL Provider (ADR-012), owns its transport on a `DedicatedRuntime`: core's dedicated current-thread runtime thread, today the private `RuntimeThread` in `provider/http.rs`, made public as `gpui_admin_core::provider::DedicatedRuntime` with the same bounded-shutdown discipline (created and dropped only on its own thread, `shutdown_timeout`, joined unless called from that thread). Every Provider future is executor-agnostic: it completes under any executor, including `futures::executor::block_on` in the conformance tests, and needs no ambient Tokio context. The S3 Object Store adapter (ADR-014) uses the same runtime type.

## Consequences

- Providers are UI-framework-free: testable as plain async with `FakeHttpClient`, implementable by Contributors who never touch the substrate (CAP-1003).
- The Conformance Suite runs Providers without any UI runtime.
- We own ~100 lines of adapter and its runtime-lifecycle care (shutdown ordering documented — upstream notes the tokio-shutdown hazard).
- The contract is transport-agnostic: HTTP is a convenience, not an assumption. Since the 2026-12-10 amendment a non-HTTP Provider takes no `HttpClient` at all rather than ignoring an injected one, and one audited runtime type carries the shutdown hazard for every adapter. These amended consequences are assumed until the PostgreSQL Provider passes conformance under `block_on`.
