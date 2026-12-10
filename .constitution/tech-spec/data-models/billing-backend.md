# Billing database `billing` — companion notes (ADR-008, R19)

**Artifact:** `backends/showcase/init/billing-backend.sql`, applied by the compose PostgreSQL's init directory: it creates database `billing` and its DDL in schema `billing`. Not in the tree yet.

## Purpose

The second Provider Binding (key `billing`) for the CAP-048 proof: a second PostgreSQL Provider instance with its own Snapshot namespace, runtime, pool, and Connectivity State. Cross-binding Relations stay P1 (CAP-034), so no column here is constrained to reference the `showcase` database.

## Entities

- **`invoices`.** `uuid` key (server-owned); `org_id` `uuid` not null, naming an organization in the `showcase` database with no referential constraint (a plain Field, no declared Relation); `number` text unique; `amount` `numeric(12,2)` not null with a CHECK that it is not negative; `due_on` `date` not null; `send_at` `time` (a local time of day); `issued_at` `timestamp` without time zone (naive); `status` enum (`draft`, `sent`, `paid`, `void`); `created_at` `timestamptz` (server-owned).
- A small seed of invoices across the seeded organizations.

## Invariants

1. Covers the kinds the default database does not: exact `numeric` with declared precision and scale, `date`, `time`, and naive `timestamp`; the presentation rules (ADR-013) render the last three without zone conversion.
2. `amount` beyond scale 2 is rejected at entry once Snapshot format 3 records the scale; the CHECK on `amount` lands on its Field.
3. Separate credentials are not required for the proof; the binding is separated by database, Provider instance, and Snapshot namespace.
