---
id: ADR-0012
status: accepted
date: 2026-12-10
certainty: settled
evidence:
  kind: ruling
  ref: .constitution/reports/2026-12-10-interview-techspec.md
  date: 2026-12-10
  note: "Ruling T2 accepts the A1 synthesis; ruling R8 in reports/2026-12-10-interview-tasks.md chose direct PostgreSQL as the first-party Provider; ruling S1 governs credential intake."
---
# ADR-012: First-Party PostgreSQL Provider over the Wire Protocol

**Status:** Accepted (TechSpec interview 2026-12-10, rulings T2 and S1; Stage 4 interview ruling R8).

## Context

CAP-047 needs one first-party Provider verified by the Conformance Suite against a real Backend. The constitution assumed a Supabase/PostgREST Provider since v0.1.0 without a ruling; the 2026-12-10 Stage 4 interview replaced it with a direct PostgreSQL Provider (R8), which pairs with the catalog Schema Source, covers any PostgreSQL host, and maps every Capability natively. `crates/gpui-admin-provider-supabase` is a four-line stub. ADR-003 assumed an injected `HttpClient` for every Provider, which a wire-protocol Provider cannot use. Credentials reach the framework as values the Adopter's code passes in, held in memory only and redacted everywhere (S1).

## Decision

- **Crate.** `crates/gpui-admin-provider-postgres` (package `gpui-admin-provider-postgres`) replaces `gpui-admin-provider-supabase`. It depends only on `gpui-admin-core`'s public `provider` and `derived` modules, never on `gpui`, `gpui-component`, or `gpui_http_client`. The facade re-exports nothing from it; Adopters depend on it directly.
- **Driver.** `tokio-postgres` 0.7.19 over `tokio-postgres-rustls` 0.14.0, pooled by `deadpool-postgres` 0.15.0 (`default-features = false`, `rt_tokio_1`). Every value travels as a positional parameter (`query_typed`, no named prepared statements); every identifier is quoted from compile-time metadata, schema, table, and column components independently.
- **Runtime.** One `DedicatedRuntime` (core's dedicated current-thread runtime thread, made public by ADR-014) and one pool per Provider Binding, so each Backend is isolated for its own Connectivity State. Provider futures are executor-agnostic: each call spawns an owned job on the binding's runtime and awaits a oneshot. Rows decode into `R::Record` on the runtime thread. Construction performs no blocking I/O and prewarms one connection in the background.
- **Capabilities.** `RandomAccess` pagination (LIMIT/OFFSET, ADR-006), `counting` (exact `count(*)` in the same snapshot as the window), `search` (escaped `ILIKE` substrings OR-ed over text Fields), `conditional_update`, and `change_feed: false`. A LISTEN/NOTIFY seam on a separate unpooled connection is the P1 change-feed path.
- **Mutations.** `update` and `delete` run as one guarded statement that compares `previous` with `IS NOT DISTINCT FROM` over the bound columns and reports whether the row existed: zero rows with the row present is `Conflict`, with the row absent is `NotFound`. `update_many` and `delete_many` fail fast with `UnsupportedQuery` before any write, because `conditional_update` is declared (OD-04; bulk actions are P1 CAP-056). `create_many` commits singular inserts independently and reports per-item outcomes.
- **Error mapping.** SQLSTATE maps into the layered taxonomy: connection loss, class 08, `57P01`, `57P03`, `53300`, `57014`, `40001`, `40P01` to `Transport { retryable: true }`; TLS verification failure and refused downgrade to `Transport { retryable: false }`; class 28 to `Unauthenticated`; `42501` to `Forbidden`; `23502`, `23503`, `23505`, `23514`, `23P01`, and `P0001` with `USING COLUMN` to `Validation` on the Fields the catalog metadata attributes; `0A000` to `UnsupportedQuery`; binding drift (`42P01`, `42703`), anything else, and unattributable constraint errors to `Provider` carrying the SQLSTATE. Core never retries a write.
- **TLS and credentials.** TLS `Require` by default with chain and hostname verification; plaintext only for loopback hosts; no downgrade-prone prefer mode. The rustls `ClientConfig` is built with `builder_with_provider(ring)`, roots from `webpki-roots` plus `rustls-native-certs` plus Adopter-supplied extra roots. The crate never reads environment variables or `.pgpass`; configuration takes credentials as values (core `Secret<T>`, ADR-016), and `Debug`, errors, and spans redact them. SQL text in spans holds identifiers and placeholders only.
- **Cancellation.** Dropping a superseded read races the query against the closed oneshot plus 250 ms; a query still running is cancelled with its `CancelToken` and its connection is discarded, so a late cancel cannot hit another query.
- **Tunable defaults.** Pool size 4, connect timeout 10 s, statement timeout 30 s, lock timeout 5 s, client deadline statement timeout plus 5 s.
- **Verification.** The public Conformance Suite runs against compose PostgreSQL on the Linux lane with skips forbidden; `insta` goldens prove the SQL translator never puts values into SQL text; live probes cover error attribution, privileges, wrong password, cancellation, redaction, and stop/start recovery; a 10M-row offset and count probe is recorded as evidence; the hosted run is deferred with release (R7b).

The public surface is recorded in `tech-spec/contracts/provider-postgres.md`.

## Alternatives considered

Two independent designs were obtained (Claude Opus and OpenAI Codex `gpt-6.2-astra`; verbatim in the appendix of `reports/2026-12-10-interview-techspec.md`, sections "A1 — PostgreSQL Provider"). They converged independently on the crate rename, `tokio-postgres` with rustls, a dedicated runtime with executor-agnostic futures, the Capability set, positional parameters and quoted identifiers, SQLSTATE mapping with Field attribution through catalog metadata, narrowing ADR-003, and keeping compose as fixture.

- **Opus design (base).** Pooling through `deadpool-postgres` rather than a hand-rolled lease, one runtime and pool per binding, and the single guarded statement with `IS NOT DISTINCT FROM` were picked from it. Its precondition-free bulk path was not picked: it would bypass the declared `conditional_update` Capability, and bulk actions are P1. Its default-on `postgres` facade feature was not picked either: both A5 designs keep the adapters independently selectable, and the A3 pick makes the Object Store adapter an opt-in crate that mirrors this one.
- **Codex design (grafts).** Bulk update and delete fail fast with `UnsupportedQuery`; TLS `Require` by default with loopback-only plaintext and no prefer mode; exact counts taken in the same snapshot as the window. Its single runtime shared by every instance and lock-then-compare transaction were not picked: a shared runtime couples Backends, and the single statement does the same work in one round trip.
- **Rejected by both:** `sqlx` (large new graph overlapping the existing `postgres` rows), a blocking `postgres` client on a thread pool (no cancellation), sharing the HTTP runtime, named prepared statements (extra round trips, break poolers), keyset pagination as the default (breaks ADR-006 random access), and a generic REST Provider (rejected in R8).

External facts are pinned by the designs' sources (all checked 2026-12-10): `tokio-postgres` 0.7.19, `deadpool-postgres` 0.15.0 and `deadpool` 0.13.1 (crates.io API, MIT OR Apache-2.0, MSRV 1.85), `tokio-postgres-rustls` 0.14.0, and PostgreSQL 17 SQLSTATE codes (https://www.postgresql.org/docs/17/errcodes-appendix.html), `RAISE ... USING COLUMN` (https://www.postgresql.org/docs/17/plpgsql-errors-and-messages.html), and B-tree null ordering (https://www.postgresql.org/docs/17/indexes-ordering.html).

## Consequences

These consequences are assumed until the Provider runs against compose and the probes are recorded.

- The first-party Provider is verified on the compose PostgreSQL alone and serves any PostgreSQL host (self-hosted, Supabase, Neon, RDS, Cloud SQL). Operators need network reach and database credentials; API-only Backend Owners wait for a later Provider (CAP-061).
- The pinned Provider contract gains two additive, conformance-paired clarifications (null ordering and per-row decode faults, `tech-spec/contracts/provider.md`) and `Resource::Id: Serialize + DeserializeOwned`; nothing else in it changes.
- OFFSET and `count(*)` cost at 10M rows is unmeasured. If the probe's p95 exceeds about one second, a keyset mode declaring `SequentialCursor` is the reserved seam.
- Transaction-mode poolers (PgBouncer, Supavisor port 6543) may drop session `SET`s; P0 documents session mode, and the client deadline still applies.
- Patching Json Fields depends on a cast path the codec must prove; a seeded NUMERIC value beyond `Decimal` range exercises the per-row decode fault.
