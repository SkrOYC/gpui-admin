# Billing database `billing` — companion notes (ADR-008, R19)

**Artifact:** `backends/showcase/init-billing/billing-backend.sql` (normative DDL for schema `billing` in database `billing`), followed by any further `*.sql` in that directory in filename order (a seed file). Not in the tree yet.

## Purpose

The second Provider Binding (key `billing`) for the CAP-048 proof: a second PostgreSQL Provider instance with its own Snapshot namespace, runtime, pool, and Connectivity State. It holds one self-contained Resource; nothing in it references the `showcase` database, and cross-binding Relations stay P1 (CAP-034).

## Entities

- **`exchange_rates`.** `uuid` key (server-owned); `currency` text not null with a CHECK on three uppercase letters; `rate` `numeric(18,8)` not null with a CHECK that it is greater than zero; `effective_on` `date` not null; a unique constraint over (`currency`, `effective_on`); `created_at` `timestamptz` (server-owned).
- A small seed: a few currencies over a few dates.

## Application path

The default database's init path cannot carry this file: `showcase seed` (`crates/gpui-admin-cli/src/cmd/showcase.rs`) concatenates every `init/*.sql` into one `psql --single-transaction` run against database `showcase`, and `CREATE DATABASE` cannot run inside a transaction or switch databases there. Decided:

1. `compose.yaml` mounts `backends/showcase/init-billing/` read-only into the `db` service, outside `/docker-entrypoint-initdb.d`.
2. A first-start script in `backends/showcase/init/` with a `.sh` extension, which `seed`'s `.sql` filter skips, runs on the container's first start: it creates database `billing` in its own session, outside any transaction, then applies `init-billing/*.sql` in filename order against `billing` in a separate `psql --single-transaction` session.
3. `showcase seed` resets `billing` in its own sessions after the `showcase` run: it creates the database when it is absent (a non-transactional command against the `postgres` database), then drops schema `billing` and applies `init-billing/*.sql` in one `--single-transaction` session against `billing`. The `showcase` transaction never contains billing SQL.

## Invariants

1. The DDL is the single source for the billing Snapshot; no column constrains a value to the `showcase` database.
2. `rate` exercises exact `numeric` with declared precision and scale; input beyond scale 8 is rejected at entry once Snapshot format 3 records the scale, and the CHECK on `rate` lands on its Field.
3. Re-seeding is repeatable: running `seed` twice leaves both databases in their seeded state.
