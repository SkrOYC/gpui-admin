# PostgreSQL Provider — public surface

Companion to `provider-postgres.meta.yaml`. Decision: ADR-012. The crate is `crates/gpui-admin-provider-postgres`; the code will be the authority for exact signatures. This file names the entities and invariants dependent work needs, not a full API.

## Entities

- **`PgConfig`.** Connection configuration built in Adopter code: host, port, database, user, password (a core `Secret<String>`), schema, TLS mode, extra root certificates, pool size, and timeouts. `PgConfig::from_url(&Secret<String>)` parses a connection URL; its error never echoes the input. The crate never reads environment variables or `.pgpass`.
- **`TlsMode`.** `Require` (default; verifies chain and hostname) or `Disable`, which is accepted only when the host is a loopback address. There is no prefer or allow mode.
- **`PgProvider`.** `Clone` handle (an `Arc` inside) that implements `DataProvider`. `PgProvider::new(binding, config)` performs no blocking I/O: it starts the binding's `DedicatedRuntime` and pool and prewarms one connection in the background. One instance per Provider Binding; two bindings never share a runtime, pool, or Connectivity State. It also implements core's optional `ConnectivityProbe` (`tech-spec/contracts/connectivity.md`) with `SELECT 1`.
- **`PgTable<R>`.** Registration of one Resource: `PgTable::derived()` for a derived Resource (table from the binding's schema and `R::KEY`, columns from the Snapshot metadata, primary key from Snapshot format 3), and a manual form the conformance fixture uses. Registration rejects a Resource whose derived binding differs from the Provider's binding. A call for an unregistered Resource returns `DataError::Provider`.
- **Defaults** (tunable through `PgConfig`): pool size 4, connect timeout 10 s, statement timeout 30 s, lock timeout 5 s, client deadline statement timeout plus 5 s.

## Invariants

1. Every value is a positional parameter; SQL text holds only quoted identifiers and placeholders. Translator goldens prove it, including identifiers containing `"` or `;`.
2. Declared Capabilities: `RandomAccess`, `counting`, `search`, `conditional_update`; `change_feed` is false.
3. Filters follow OD-03 SQL null semantics; `Contains` is a literal, case-sensitive substring with wildcards escaped in the parameter; search is an escaped case-insensitive substring OR-ed across the registered text Fields and AND-ed with the filters. A filter value whose kind does not fit its Field, a filter on a Json Field, or a non-null `extension` is rejected with `UnsupportedQuery` before dispatch.
4. Sort keys are followed by the primary key unless the last key is unique and not null, so windows are deterministic. Nulls sort largest, matching the pinned contract (`provider.md`, X3).
5. The exact count is taken in the same snapshot as the window.
6. `update` and `delete` are one guarded statement comparing `previous` with `IS NOT DISTINCT FROM`; zero rows with the row present is `Conflict`, with the row absent is `NotFound`. `update_many` and `delete_many` fail fast with `UnsupportedQuery` before any write.
7. A row that fails to decode degrades that row into `GetListResult::drifted` (X3), not the window.
8. SQLSTATE maps per ADR-012; a constraint error lands on every Field the catalog attributes to the constraint, with the server message; an unattributable one is `Provider` carrying the SQLSTATE.
9. Credentials never appear in `Debug`, `Display`, error chains, or spans; parameter values are never logged.
10. Dropping a superseded read cancels its query and discards that session; no later query can receive the cancel.

## Verification hooks

The conformance test reads its database URL from `GPUI_ADMIN_TEST_PG_URL`; an unreachable database prints `SKIPPED`, which the Linux lane's existing SKIPPED gate fails. Decided, not built: with `GPUI_ADMIN_REQUIRE_PG=1` the test itself fails instead of skipping; nothing defines the variable yet, and the Provider work adds it to the test and to the Linux job in `ci.yml`. Each factory call creates a fresh schema and drops it afterwards. The live recipe is `postgres-conformance` in `guidelines.md`.
