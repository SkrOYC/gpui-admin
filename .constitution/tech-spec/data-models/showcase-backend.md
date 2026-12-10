# Showcase database `showcase` — companion notes (ADR-008, R9)

**Artifact:** `backends/showcase/init/showcase-backend.sql` (normative DDL), applied with `showcase-seed.sql` from `backends/showcase/init/` in filename order. The compose PostgreSQL (`postgres:17.7`) runs it into database `showcase`, schema `showcase`. Raw SQL lives only there.

## Purpose

The default Provider Binding's Backend for the final showcase (CAP-059), the catalog frontend's introspection fixture, PostgREST's OpenAPI source for the second frontend, and the dataset the PostgreSQL Provider's live probes use. The Conformance Suite does not use these tables; it creates a fresh schema per factory call.

## Current entities (verified)

Enums `user_status` and `ticket_priority`; tables `organizations`, `users` (belongs to an organization; unique email), and `tickets` (belongs to an organization, optionally assigned to a user; `updated_at` touched by a trigger). Server-owned columns are the `uuid` keys and timestamps with defaults. Role `showcase_anon` has read and write on the schema for PostgREST.

## Growth decided 2026-12-10 (R9)

One helpdesk domain, grown so the showcase and the Provider exercise every P0 kind and failure path. Invoices live in the second database (`billing-backend.md`, R19).

- **`tags`.** Key `bigint` generated identity (server-owned), `name` text not null and unique with a CHECK that it is non-blank and at most 40 characters, `color` text with a CHECK on a `#rrggbb` pattern.
- **`ticket_tags`.** Pure junction with a composite primary key (`ticket_id`, `tag_id`), each referencing its table's key; the Snapshot captures the ordered key (format 3), and the declarations use `many_to_many` (CAP-033).
- **Ticket attachments.** `tickets` gains two nullable `jsonb` columns holding a serialized `ObjectRef`: one declared with the `FileUpload` widget and one with `ImageUpload`. With no Object Store configured they degrade to reference-as-text (CAP-049).
- **Field-attributable CHECK constraints.** Single-column CHECKs that the Provider attributes to one Field (CAP-022): non-blank `tickets.title`, non-blank `organizations.name`, a basic pattern on `users.email`.
- **Seed.** Enough rows to browse and to show junction multi-select; the 10M-row volume for NFC-01 stays a separate seeding script owned by the showcase work.

## Invariants

1. The DDL is the single source; the CLI equivalence fixtures re-baseline in the same change that grows it (R9).
2. No credentials beyond the fixed, localhost-bound contributor credentials in `compose.yaml`.
3. Every grown constraint that should land on a Field constrains exactly one column, so attribution is unambiguous.
