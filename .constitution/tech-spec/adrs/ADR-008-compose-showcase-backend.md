---
id: ADR-0008
status: accepted
date: 2026-07-09
certainty: assumed
assumption: "Accepted in the 2026-07-09 Stage 3 session. The 2026-08-21 realign amended it to add MinIO (reports/2026-08-21-interview-realign.md, CAP-608). The original acceptance has no interview file in reports/, so the decision stays assumed."
---
# ADR-008: Repo-Contained Compose Stack as the Showcase Backend

**Status:** Accepted.

## Context

CAP-604/1001 require a real, publicly reachable Backend class for the verified Provider and the showcase. Options: depend on a hosted third-party instance (fragile, credential-bound, violates reproducibility) or ship the environment.

## Decision

`backends/showcase/compose.yaml`: **PostgreSQL 17 + PostgREST 13 + MinIO (S3-compatible object store)**, seeded by `backends/showcase/init/showcase-backend.sql`. This is simultaneously: the introspection target for the catalog frontend, a realistic OpenAPI source (PostgREST serves a generated description) for the second frontend, the live Backend for the Supabase/PostgREST Provider, the Object Store behind file/image fields (CAP-608), and the Conformance Suite's integration target in CI.

## Consequences

- One `docker compose up` gives any contributor the full E2E environment; CI runs conformance against it on the Linux lane.
- The demo exercises the *same* stack class as the first-party Provider's production target (PostgREST is Supabase's data API), so showcase and verification never diverge; MinIO keeps the Object Store story reproducible for the same reason.
- Container tooling becomes a contributor prerequisite (documented); the showcase app itself still builds and runs against a mock Provider without it.

> **Amendment (2026-08-21 realign):** MinIO added per CAP-608 (Object Store P0 via S3-compatible first-party implementation).

> **Observed (2026-12-10, EPIC-E):** compose pins `postgres:17.7`, `postgrest/postgrest:v13.0.7`, and `cgr.dev/chainguard/minio` by digest, because the community MinIO images were withdrawn from Docker Hub and Quay.io. PostgREST 13 serves a Swagger 2.0 description, which `introspect openapi` reads. `showcase seed` re-applies `init/*.sql` in filename order (normative DDL, then `showcase-seed.sql`) and reloads the PostgREST schema cache. CI starts the stack on the Linux lane best-effort until EPIC-T makes that step required.
