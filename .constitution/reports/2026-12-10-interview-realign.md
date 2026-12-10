# Interview record — Wave 1 realign (2026-12-10)

Post-wave alignment after EPIC-B (#8) and EPIC-E (#9) merged and `reconcile` ran (`reports/2026-12-10-reconciliation-2.yaml`). Operator direction for this pass, verbatim: "You work until all is merged and the new Wave 1 is unblocked completely and the constitution has no gaps nor pending areas. Work autonomously, don't ask, just do." Every ruling below takes the register's recommended option or the code's observed behavior; none changes product scope. Reopen any of them through `/interview`.

## Decision register

| Id | Ruler | Ruling |
| :--- | :--- | :--- |
| OD-01 | Operator | Keep audit log and record revisions rejected for v1. The out-of-scope records stand; a later version reconsiders them only through a Stage 1 Evolution pass, and only as declared Capabilities. |
| OD-02 | Operator | v1 concurrency stays the mid-edit drift warning plus ConditionalUpdate. Advisory locking and field-level merge stay rejected for v1; any later direction composes with that pair. |
| OD-03 | Stage 3 | SQL null semantics: `Eq`, `Neq`, `In`, `Gt`, `Gte`, `Lt`, `Lte` against a null operand or a null field value match no row; `IsNull` and `IsNotNull` are the only nullness tests. Recorded in `tech-spec/contracts/provider.md`. |
| OD-04 | Stage 3 | `update_many` and `delete_many` may fail fast with `UnsupportedQuery`, writing nothing, only when the Provider declares `conditional_update`; otherwise they return a per-item `BulkResult`. Recorded in `provider.md`. |

## Stage 1 candidate terms

Both execution candidate terms are adopted into `prd/glossary.yaml`: **Conformance Obligation** (EPIC-B) and **Weak-Truth Marker** (EPIC-E).

## Stage 3 routed items

| Routed item | Ruling |
| :--- | :--- |
| SyncProvider delivery timing | Feed delivery is executor-driven: an event is observable once the subscriber's executor polls; no Provider owes delivery without one. Conformance waits a bounded number of cooperative yields. Recorded in `provider.md`. |
| FieldSet capacity (contract_shape, 1d8588d) | Adopted: `FieldSet<F>` is a `u128` mask, so a Resource declares at most 128 Fields, enforced by a compile-time assertion. Recorded in `provider.md`. |
| Conformance public API (contract_shape, db91137) | Adopted: `run`, `run_with_feed`, `run_auth` return a `Report` of `ObligationResult` (`Passed`, `Failed { observed, required }`, `Skipped`); obligation ids are stable constants in `obligations::*`. Recorded in `provider.md`. |
| MockProvider binding (pattern, db91137) | Adopted: `MockResource<R>` function-pointer callbacks bind any Resource without derive support. Recorded in `provider.md`. |
| MinIO image source (ADR-008) | Recorded as an ADR-008 consequence: Docker Hub and Quay community MinIO images were withdrawn, so compose pins `cgr.dev/chainguard/minio` by digest. |
| PostgREST Swagger 2.0 | `cli.md` and `schema-snapshot.md` state that `introspect openapi` reads OpenAPI 3.0/3.1 and the Swagger 2.0 description PostgREST 13 serves. |
| Snapshot equivalence convention (contract_shape, 7307160) | Adopted into `schema-snapshot.md`: API-side uncertainty is a per-Field Weak-Truth Marker in the `INFERRED` table; equivalence is byte-identity except the `// source:` line and marked Fields' lines. |
| Order-preserving JSON reader and std-only HTTP GET (pattern, 7307160) | Adopted as the current CLI pattern in `guidelines.md`; HTTPS and YAML input are planned in EPIC-T, which owns the dependency change. |
| Showcase compose pins (dependency, abfcc24) | Adopted: `postgres:17.7`, `postgrest/postgrest:v13.0.7`, Chainguard MinIO by digest; `showcase seed` re-applies `init/*.sql` in filename order and reloads the PostgREST schema cache. Recorded in ADR-008 and `guidelines.md`. |
| CLI exit discipline (convention, 56e91fe) | Adopted into `cli.md`: diagnostics on stderr, clap usage errors exit 1, unfinished verbs print `not yet implemented` and exit 1. |
| ICU4X and keyring rows (TS-004) | Removed from the bill of materials: both serve P1 capabilities (CAP-210, CAP-702) no planned ticket owns. The compatibility policy names them; the ticket that adopts each adds its row with the locked version. |

## Stage 4 obligations

The four EPIC-E follow-ups (HTTPS `--spec` URLs, YAML API descriptions, PostgreSQL TLS, a non-optional Linux live-introspection lane) move to the new EPIC-T, whose tickets `replaces` them. EPIC-T is a foundation epic with no dependency, so it joins the first eligible wave.
