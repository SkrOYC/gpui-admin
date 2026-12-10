---
id: ADR-0008
status: accepted
date: 2026-07-09
certainty: settled
evidence:
  kind: ruling
  ref: .constitution/reports/2026-12-10-interview-techspec.md
  date: 2026-12-10
  note: "The 2026-12-10 amendment (ruling T2, A1 synthesis; Stage 4 interview rulings R8, R9, and R19 in reports/2026-12-10-interview-tasks.md) is the ruled form of this decision. The 2026-08-21 realign added MinIO (reports/2026-08-21-interview-realign.md, CAP-049). The original 2026-07-09 acceptance has no interview file in reports/."
---
# ADR-008: Repo-Contained Compose Stack as the Showcase Backend

**Status:** Accepted (2026-07-09); amended 2026-08-21 (MinIO) and 2026-12-10 (Provider target, second database).

## Context

CAP-047 and CAP-059 require a real, reproducible Backend for the verified Provider and the showcase. Options: depend on a hosted third-party instance (fragile, credential-bound, violates reproducibility) or ship the environment.

## Decision

`backends/showcase/compose.yaml`: **PostgreSQL 17 + PostgREST 13 + MinIO (S3-compatible object store)**, seeded from `backends/showcase/init/`. The stack is the fixture and introspection source: the introspection target for the catalog frontend, a realistic API description (PostgREST serves a generated one) for the second frontend, the Object Store behind File and Image Fields (CAP-049), and the integration target CI runs against on the Linux lane.

> **Amendment (2026-12-10, TechSpec interview, ruling T2; rulings R8, R9, R19):** the stack no longer names the first-party Provider's target. The first-party Provider is the PostgreSQL Provider (ADR-012), and the compose PostgreSQL is its CI Backend: the Conformance Suite and the Provider's live probes run against it on the Linux lane with skips forbidden. PostgREST stays only as the OpenAPI introspection source; no first-party Provider talks to it. The default database `showcase` grows per R9, including organization invoices with a real Relation to organizations (`tech-spec/data-models/showcase-backend.md`). PostgreSQL gains a second database, `billing`, holding one self-contained Resource (`exchange_rates`), so two PostgreSQL Provider instances with separate Snapshot namespaces prove CAP-048 (R19); its DDL lives in `backends/showcase/init-billing/`, applied in its own session by a first-start script and reset by `showcase seed` in its own session, never inside the `showcase` seed transaction (`tech-spec/data-models/billing-backend.md`). MinIO gains a one-shot bucket creation step and a readiness poll, because the image has no compose healthcheck, so the S3 port suite (ADR-014) runs against it.

## Consequences

- One `docker compose up` gives any contributor the full end-to-end environment; CI runs the PostgreSQL Provider's conformance and the S3 port suite against it on the Linux lane. These amended consequences are assumed until those suites run there.
- The compose PostgreSQL is the same server class the Provider targets in production, so showcase and verification never diverge; MinIO keeps the Object Store story reproducible for the same reason.
- Container tooling becomes a contributor prerequisite (documented); each feature example still builds and runs against `MockProvider` without it (R18).

> **Amendment (2026-08-21 realign):** MinIO added per CAP-608 (Object Store P0 via S3-compatible first-party implementation).

> **Observed (2026-12-10, EPIC-E):** compose pins `postgres:17.7`, `postgrest/postgrest:v13.0.7`, and `cgr.dev/chainguard/minio` by digest, because the community MinIO images were withdrawn from Docker Hub and Quay.io. PostgREST 13 serves a Swagger 2.0 description, which `introspect openapi` reads. `showcase seed` re-applies `init/*.sql` in filename order (normative DDL, then `showcase-seed.sql`) and reloads the PostgREST schema cache. Since EPIC-T the Linux lane starts the stack as a required step and fails on any `SKIPPED` marker in the test output (`.github/workflows/ci.yml`).
