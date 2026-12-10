# Interview record — TechSpec (Stage 3), remaining P0 horizon (2026-12-10)

Target: TechSpec (`specifying-technical-implementation`), Evolution mode, decisions pass. Upstream: prd v0.3.0, architecture v0.3.0, and the Stage 4 interview `reports/2026-12-10-interview-tasks.md` (its Stage 3 handoff list and addendum). Authorized by the operator as a step of the realignment chain, with a pause before Stage 4. Communication channel: this Claude Code CLI session. Revision: designs were briefed at `897f644` (before the docs branch was restacked onto PR #26); the restack changed only pin versions and notes in `tech-spec/`, none of which the designs depend on.

Calibration: reconnaissance reused from the Stage 4 interview (tech-spec readiness and capability-delivery reports, same revision); no new reconnaissance agents and no spikes. Design it twice for every ADR-level choice: one Claude Opus designer (Agent tool) and one OpenAI Codex designer (`gpt-6.2-astra`, high effort, read-only sandbox, live web search) per question, with identical briefs, neither seeing the other's output nor the interviewer's view. No register entry was created: every question was ruled.

## Rulings

| # | Question | Ruling | Note |
| :--- | :--- | :--- | :--- |
| S1 | How database and object-store credentials reach the framework in P0 | As values passed in by the Adopter's code (which may read environment variables, files, or a vault); the framework holds them in memory only, redacts them in every log and debug path, and never persists them. The P1 session kit later adds Operator login and the OS keychain. | Recommended option. |
| S2 | Drafts at rest in P0 | Under the per-user directory with user-only permissions (`0700` directories, `0600` files on Unix), in plaintext, never containing credentials, deleted on save or discard. Encryption is a later Adopter opt-in. | Recommended option. |
| T1 | Designers for the five ADR-level choices | One Opus and one Codex designer per ADR. | Recommended option. |
| T2 | Accept the synthesis below as the Stage 3 decisions | Accepted as synthesized. | Recommended option. |
| T3 | When a Draft clears on save (CAP-025 "clears only on confirmed save") | On Backend confirmation. Save marks the Draft submitted and flushes it immediately; it is deleted only when the Backend confirms the change; Undo returns it to active; a rejection keeps it; after a crash a submitted Draft restores, and is deleted silently when Backend truth already equals it. Needs a Stage 2 patch: `flow-mutation-lifecycle` says the clear happens "as those acts begin". | Recommended option. The alternative (clear when the save begins) loses typed input on a crash inside the Undo Window, because Pending Changes live in memory and there is no durable queue (`prd/out-of-scope/offline-first.md`). |

## Synthesis (ruling T2)

Every pair converged independently on its core decision, across two model families. Base picks and grafts:

### ADR A1 — first-party PostgreSQL Provider (Stage 3 writes it as ADR-012)

- Converged: crate `gpui-admin-provider-postgres` replacing `gpui-admin-provider-supabase`; `tokio-postgres` 0.7.19 and `tokio-postgres-rustls` 0.14.0 (both locked); a dedicated runtime thread with executor-agnostic futures; Capabilities RandomAccess pagination, counting, search, and conditional update, no change feed (a LISTEN/NOTIFY seam on a separate connection at P1); every value a positional parameter, every identifier quoted; SQLSTATE mapped into the layered taxonomy, constraint errors attributed to typed Fields through catalog metadata; ADR-003's injected-HttpClient clause narrowed to HTTP Providers; ADR-008 keeps the compose stack as a fixture and introspection source but no longer names the Provider's target.
- Picked: pooling with `deadpool-postgres` 0.15.0 (Opus) rather than a hand-rolled lease; one runtime and pool per Provider Binding (Opus), isolating Backends for the per-Backend Connectivity State; guarded update and delete as one statement comparing `previous` with `IS NOT DISTINCT FROM` (Opus); `update_many` and `delete_many` fail fast with `UnsupportedQuery` while conditional update is declared (Codex; Opus's precondition-free bulk path would bypass the declared Capability, and bulk actions are P1 CAP-056); TLS `Require` by default with hostname verification, plaintext only for loopback, no downgrade-prone prefer mode (Codex); Adopter-supplied extra root certificates (both); cancellation of a superseded read discards its session so a late cancel cannot hit another query (both); exact counts taken in the same snapshot as the window (Codex), with memoization left to the 10M-row probe.
- Defaults to record as tunable: pool of 4, connect timeout 10 s, statement timeout 30 s, lock timeout 5 s.
- Verification: the public Conformance Suite against compose PostgreSQL on the Linux lane with skips forbidden; insta goldens for the SQL translator proving values never reach SQL text; live error-attribution, privilege, wrong-password, cancellation, redaction, and stop/start recovery probes; a 10M-row offset and count probe recorded as evidence; the deferred hosted run (R7b).

### ADR A2 — temporal and number presentation (ADR-013)

- Converged: `jiff` 1.1.1 with `tzdb-bundle-always`; `time` and `rust_decimal` stay the only public scalar types and jiff never appears in a public signature; a zone override declared on `Projection`, defaulting to the machine zone; aware instants always print their offset and zone label; naive timestamps, dates, and times never touch a zone; gap input rejected, fold input requires an explicit offset choice (no automatic pick); exact decimal display and input through `Decimal::from_str_exact` with no float path; one presentation seam that P1 CAP-015 extends with a locale policy; an unknown declared zone fails at boot.
- Picked: placement in `gpui-admin-core::present`, pure and headless, because Drafts and Deep Links need the same canonical text (Opus); system zoneinfo preferred with the bundle as fallback, jiff's default (Opus). Measured by the Opus designer: jiff is already compiled through `gpui-base`/`gpui-component` 0.13.0; the bundle adds about 258 KB stripped; boot zone resolution took 0.08 to 10 ms; about 180 ns per formatted cell.

### ADR A3 — S3-compatible Object Store (ADR-014)

- Converged: own AWS SigV4 header signing over the workspace's `reqwest`, `ring`, and rustls, with `quick-xml` for S3 responses; rejected the AWS SDK (smithy runtime, `aws-lc-rs` C build, environment and instance-metadata credential discovery, checksum defaults that break S3-compatible stores), `object_store` (forces `aws-lc-rs` or a large graph, instance-metadata path, no per-upload progress), and `rusty-s3` and `rust-s3` (credential-bearing URLs or bundled discovery); random 128-bit object keys so every upload is fresh and retry-safe; multipart above a threshold with abort on failure or cancellation; the full Complete response parsed even on HTTP 200; credentials as values only (S1); verification by AWS's published SigV4 vectors plus a port suite against MinIO.
- Picked: a separate opt-in crate `gpui-admin-object-store-s3` (Codex), mirroring the Provider crate; core's dedicated runtime thread becomes a public `DedicatedRuntime` both adapters use (both A1 and A3 designs wanted this); a delete guard refusing keys this process did not upload (Opus); monotonic acknowledged-bytes progress (Codex); after a lost Record acknowledgement, never delete the upload until non-commit is proven, otherwise report a possible orphan (Codex, an amendment to the Object Store contract commentary); `quick-xml` at the locked 0.41 line when its API suffices, to avoid a second version; thresholds configurable (default single PUT up to 16 MiB, 8 MiB parts).

### ADR A4 — Drafts persistence (ADR-015)

- Converged: one versioned JSON file per Draft in the Local State Store (BND-15); atomic replace (write, fsync, rename, directory fsync); `0700` directories and `0600` files created that way; a key of Provider Binding, `Resource::KEY`, and Record id or create slot; raw input stored verbatim, including invalid input; per-Field baseline digests so a restore names the Fields changed on the Backend (CAP-023); a declaration fingerprint, with removed or incompatible Fields kept as read-only recovered input; a single process-wide writer coalescing writes; a generated JSON Schema; Windows permissions verified before the P1 Windows lane enables Drafts.
- Picked: `dirs::data_local_dir()`, so Drafts never land in synced or roaming profiles (Opus); SHA-256 file names from `sha2` (already locked) over a hand-rolled hash (Codex); debounce 500 ms with a 2 s maximum; clearing per ruling T3; Password Fields and a builder `no_draft()` opt-out excluded from Drafts (Opus).

### ADR A5 — Adopter composition API (ADR-016)

- Converged: an owned, value-typed builder; a Snapshot-namespace marker type emitted by the macros, so binding a Resource to the wrong Provider fails to compile; `build()` performs no I/O, runs every boot assertion plus composition checks, and returns all issues together; `run()` owns the GPUI event loop, sets the application id and window title, and restores the Workspace before demanding data; local-state locations chosen in code; additive growth to P1 (session, permissions, custom actions) through non-exhaustive configuration; no new crates.
- Picked: the builder lives in `gpui-admin-ui::app` and the facade re-exports it, because the guidelines define the facade as re-exports only (Opus); plain chaining such as `Binding::new(...).resource(...)` (Codex); core gains a redacting `Secret<T>` built on `zeroize` (already locked), shared by both adapters (Opus); a lenient sidebar where ungrouped Resources appear in a default section (Codex), easing the 30-minute path; the per-Resource `.provider("...")` string stays and is verified against the namespace at boot, with its removal decided before 0.1.0.

### Cross-cutting decisions

- X1: `Resource::Id` gains `Serialize + DeserializeOwned`. Draft keys, Deep Links, and the Provider codec need it; every Id in the tree already satisfies it.
- X2: Snapshot format 3 captures the ordered primary key and numeric precision and scale. The current id heuristic is wrong for composite keys, including the junctions CAP-033 needs, and PostgreSQL silently rounds digits beyond a column's scale, which forms cannot reject without knowing it. The format change rides the same equivalence re-baseline as the showcase schema growth (R9).
- X3: additive changes to the pinned Provider contract with paired conformance changes: null ordering is pinned as nulls sort largest (PostgreSQL's index-served default; the mock currently sorts nulls first), and `GetListResult` gains a `drifted` list so one undecodable row degrades one row instead of failing its window (NFC-20).
- X4: the scaffold emits Undo Window inheritance instead of an explicit 5 s override on every Resource, so an application-wide default can apply; emitted Snapshots reference types through the facade so Adopters need no extra dependencies.

## Stage 2 patch required

`architecture/flows/flow-mutation-lifecycle.md` (Draft chapter): replace "the clear happens as those acts begin, not as a lifecycle state" with the T3 behavior. Patch lane: no scope or boundary change.

## Handoff to Stage 3

Decisions pass in Evolution mode on branch `docs/stage-4-interview-record`, authorized by the chain; stop before Stage 4. Write ADR-012 to ADR-016 from the synthesis, each citing both designs in the appendix under "Alternatives considered"; amend ADR-003 and ADR-008; record S1, S2, X1 to X4; then work the Stage 3 list in `reports/2026-12-10-interview-tasks.md` (contracts for the form input catalog, Shell, Follow and Edit focus, the connectivity state machine, the deep-link parser recipe; the `gpui-admin-drift` crate; the showcase schema growth and second database; the manifest rule R16 and R16b; the `examples/<feature>/` convention and live recipes; stale rows and unapplied reconciliation patterns; sidecar settlements). External facts cited by the designs are pinned in the appendix with URL, version, and date; Stage 3 cites them as `external` evidence rather than fetching them again.

## Appendix — the ten designs, verbatim


### A1 — PostgreSQL Provider: Claude Opus designer

#### A1: the first-party PostgreSQL Provider

##### 1. Decision

The placeholder crate becomes **`gpui-admin-provider-postgres`** (`crates/gpui-admin-provider-postgres`; the name was unclaimed on crates.io on 2026-12-10). It is a pure-Rust Provider built on **`tokio-postgres` 0.7.19**, which is already locked through `postgres`, with a small pool from **`deadpool-postgres` 0.15.0**. Each Provider instance, which means each Provider Binding, runs its I/O on its own dedicated current-thread tokio runtime and returns futures that work under any executor.

It declares these Capabilities:
- `RandomAccess` pagination (LIMIT/OFFSET)
- `counting`
- `search` (ILIKE)
- `conditional_update` (a guarded UPDATE or DELETE in a single statement)
- `change_feed: false`

All SQL text is built from quoted identifiers that come from compile-time metadata. All values travel as `query_typed` parameters: one round trip, no named prepared statements. The pinned Provider contract does not change. I propose two paired clarifications (null ordering, and per-row decode faults) and one additive core item.

##### 2. Design

**Placement and dependency direction.** The crate depends on `gpui-admin-core`'s public `provider` and `derived` modules only. It does not depend on `gpui` or `gpui_http_client`. Modules: `config`, `tls`, `pool`, `table`, `sql` (a pure translator), `codec`, `error`, `provider`. The `gpui-admin` facade re-exports it behind a `postgres` feature that is on by default.

**ADR-003.** "Async fn in trait" stays. The HttpClient clause is amended to read: *HTTP Providers receive the injected `HttpClient`. A Provider that speaks another protocol owns its transport on a dedicated runtime thread with bounded shutdown. Every Provider future is executor-agnostic.*
- Core's private `RuntimeThread` (`provider/http.rs`) becomes a public `provider::DedicatedRuntime`. This is additive and unpinned, and both adapters use it, so there is one audited shutdown-hazard implementation.
- A new ADR-012 records this Provider.
- ADR-008 loses "live Backend for the Supabase/PostgREST Provider". PostgREST stays only as the OpenAPI introspection source.

**Types (sketch).**
```rust
pub struct PgConfig { /* tokio_postgres::Config + TlsMode + timeouts + pool_size + schema */ }
impl PgConfig {
  pub fn from_url(url: &str) -> Result<Self, PgConfigError>;   // error never echoes input
  pub fn tls(self, mode: TlsMode) -> Self; // Disable | Prefer | Require { extra_roots }
  pub fn schema(self, s: &str) -> Self;   pub fn pool_size(self, n: usize) -> Self; // 4
  pub fn statement_timeout(self, d: Duration) -> Self;                            // 30 s
}
#[derive(Clone)] pub struct PgProvider { /* Arc<Inner> */ }
impl PgProvider {
  pub fn new(binding: &'static str, cfg: PgConfig) -> Result<Self, PgBuildError>; // no blocking I/O
  pub fn register<R: Resource>(self, t: PgTable<R>) -> Result<Self, PgBuildError>;
  pub async fn ping(&self) -> Result<Duration, DataError>;
  pub fn shutdown(&self);
}
impl<R: DerivedResource> PgTable<R> where R::Id: Serialize, R::Field: Send + Sync {
  pub fn derived(fields: &'static [R::Field]) -> Self; // table = (schema, R::KEY)
}
impl<R: Resource> PgTable<R> { pub fn manual(table: PgIdent, cols: &[PgColumn], fields: &'static [R::Field], id: fn(&R::Id) -> serde_json::Value) -> Self; }
// builders: .table(schema, name), .id_column(f), .search(&[f]), .version_column(f)
```
- **Lookup.** Bindings are looked up by `R::KEY` in a `HashMap<&str, Arc<dyn Any + Send + Sync>>` and downcast. This is the same pattern `MockProvider` uses, and it is needed because `get_list<R: Resource>` cannot add bounds.
- **Registration checks.** `derived()` rejects a Resource whose `DERIVED.binding` differs from the Provider's binding, so a billing Resource can never be wired to the default database. The id column follows the macro's rule (`id`, else the first field that is server-owned and unique), and `.id_column` overrides it. Calling a Resource that was never registered returns `DataError::Provider`.

**Runtime model.**
- Each call builds an owned job (SQL, typed parameters, a decode function pointer), spawns it on the binding's runtime, and awaits a `tokio::sync::oneshot`.
- Rows decode into `R::Record` on the runtime thread, which keeps GPUI's foreground thread free.
- Failures cross back in a type-erased form, `PgReject { sqlstate, message, field_indexes }`, because `MutationError<R>` cannot be proven `Send`. The caller-side future maps the indexes to `R::Field`.
- Translation runs over a non-generic `TableShape`. Each Resource therefore adds only a thin monomorphized shell (NFC-10).
- Construction spawns the thread and prewarms one connection in the background (NFC-02).

**Pool, timeouts, cancellation.**
- Pool: at most 4 connections, matching the SPK-GA-C005 in-flight cap. A post-create hook runs `SET statement_timeout`, `lock_timeout = 5s`, and `application_name`. Connections use TCP keepalives and a 10 s connect timeout. The client-side deadline is the statement timeout plus 5 s.
- Cancellation: when the Replica bumps a generation, it drops the read future, which closes the oneshot. The job then races its query against "closed, plus 250 ms".
  - A query that finishes in time returns its connection to the pool normally.
  - A slower query gets `CancelToken::cancel_query`, and its connection is discarded with `Object::take`. The connection was held exclusively, so the cancel can never hit a later query.

**Codec.**
- The projection lists columns in `FieldIdent` index order; enum columns are selected as `::text`.
- Each column is decoded through postgres-types (`with-time-0_3`, `with-uuid-1`, `with-serde_json-1`) and `rust_decimal`'s `db-tokio-postgres`. The decoded values form a `serde_json::Value` array, which `from_value::<R::Record>` turns into a Record. Derived structs and tuple Records both accept positional sequences, and each scalar round-trips through its own Serialize/Deserialize pair. That makes the codec independent of `time`'s human-readable feature, and `Decimal` stays exact because it serializes as a string.
- Writes go the other way: `CreatePayload` or `previous` is serialized to JSON, then converted to a typed parameter per column kind.
- A lazy describe probe runs once per table. It reads `format_type` per column (for enum and JSON casts), the column lists of each constraint (for error attribution), and column presence (run-time binding drift becomes a clear `Provider` error).

**Query translation.**
- `Eq/Neq/Gt/Gte/Lt/Lte`: `col <op> $n`. SQL's three-valued logic is exactly OD-03.
- `In`: `col = ANY($n::type[])`.
- `IsNull/IsNotNull`: `IS [NOT] NULL`.
- `Contains`: case-sensitive `LIKE '%'||$n||'%' ESCAPE '\'`, with the wildcards escaped in the parameter.
- Search: `ILIKE` OR-ed over the Text columns (or the configured list), AND-ed with the filters.
- Rejected with `UnsupportedQuery` before dispatch: a kind mismatch, filtering a Json field, or a non-null `extension` (P0 documents no extension keys).
- Sort keys are followed by the primary key unless the last key is unique and NOT NULL, so windows are deterministic.

**Windows and Capabilities.**
- `Window::Range` maps to LIMIT/OFFSET (ADR-006).
- `total` comes from `count(*)`, pipelined on the same connection as the window. It is memoized per query signature for 5 s and invalidated by this Provider's own writes on that Resource.
- **Keyset is a reserved seam:** a constructor mode that would declare `SequentialCursor`, with a versioned opaque cursor holding the sort-key values, the primary key, and a query hash. It gets built only if the 10M offset probe (§6) fails.

**Mutations.**
- `create`: `INSERT … RETURNING *`.
- `update`/`delete`: one CTE statement. It updates or deletes `WHERE pk AND precondition RETURNING`, and also reports whether the row existed. Zero rows with the row present is `Conflict`; zero rows with the row absent is `NotFound`. Everything happens in one snapshot.
- Precondition: `col IS NOT DISTINCT FROM $prev` over every bound column (Json compared as `::jsonb`), or only `.version_column` when one is set.
- Bulk forms pipeline singular statements without preconditions, as OD-04 allows. Each one autocommits, has its own Sync, and yields its own outcome. A wholesale `Err` happens only for up-front rejection.

**Error mapping** (codes checked against the PostgreSQL 17 docs):

| Source | Taxonomy |
|---|---|
| I/O error, closed connection, connect timeout, 08xxx, 57P01, 57P03, 53300, 57014, 40001, 40P01 | `Transport{retryable:true}` (core never retries mutations) |
| TLS verification failure, sslmode downgrade refused | `Transport{retryable:false}` |
| 28000, 28P01 | `Unauthenticated` |
| 42501 (privileges, RLS) | `Forbidden` |
| 23502 (`column`), 23505/23503/23514/23P01 (`constraint`, mapped to columns by the probe), P0001 with `USING COLUMN` | `Validation` on those Fields; the message is the server message or an Adopter per-constraint override |
| 0A000 | `UnsupportedQuery` |
| 42P01/42703 (binding drift), anything else, or a constraint error that cannot be attributed | `Provider` (carries the SQLSTATE; the detail text is redacted from logs) |

**Connectivity (CAP-064).** The core Gateway's state machine reads only taxonomy outcomes: retryable transport failures mean degraded, repeated connect failures mean unreachable. The Provider also offers `ping()` (`SELECT 1`) for recovery probing. I recommend the Stage 3 connectivity contract add an optional `ConnectivityProbe` trait that this Provider implements.

**TLS and credentials.**
- TLS uses `tokio-postgres-rustls` 0.14.0. The rustls `ClientConfig` is built with `builder_with_provider(ring)`, so it does not depend on a process-wide default. Roots are `webpki-roots` plus `rustls-native-certs` (same as the CLI), plus Adopter-supplied extra roots, which RDS and Supabase direct connections need.
- `Require` always verifies the chain and hostname.
- Following ruling S1, the library never reads environment variables or `.pgpass` (tokio-postgres does neither).
- `Debug` output redacts the password (tokio-postgres already does) and URL userinfo (core's `redact_uri`).
- Spans log the binding, Resource, operation and SQL text. SQL text holds only identifiers and placeholders; parameter values are never logged.

**Two bindings and onboarding.**
- Ruling R19 is two `PgProvider` instances, `"default"` on the `showcase` database and `"billing"` on a new compose database. Each has its own runtime thread, pool, connectivity state and Snapshot namespace.
- CAP-060 onboarding: `introspect postgres` → `scaffold` → Adopter-owned `main.rs` reads `DATABASE_URL` and calls `PgProvider::new("default", PgConfig::from_url(&url)?)` with one `.register(PgTable::derived(&XField::ALL))` per Resource. The Scaffolder emits those registration lines.
- Change feed seam: a dedicated unpooled connection using LISTEN/NOTIFY, or logical replication, to be decided at P1.

##### 3. Dependencies

| Crate | Version | License | MSRV | Why |
|---|---|---|---|---|
| tokio-postgres | 0.7.19 (locked) | MIT OR Apache-2.0 | 1.85 | Wire protocol, `query_typed`, `CancelToken`, `DbError` fields |
| deadpool-postgres | 0.15.0 (`default-features=false`, `rt_tokio_1`) | MIT OR Apache-2.0 | 1.85 | Recycling, `Object::take`. New in the lock: `deadpool` 0.13.1 and `deadpool-runtime` |
| postgres-types | 0.2.15 (locked; features time-0_3, uuid-1, serde_json-1) | MIT OR Apache-2.0 | n/a | Scalar FromSql/ToSql |
| rust_decimal | 1.43.0 (add `db-tokio-postgres`) | MIT | 1.67.1 | Exact NUMERIC (CAP-312) |
| tokio-postgres-rustls, rustls, webpki-roots, rustls-native-certs, tokio, futures, serde, serde_json, thiserror, tracing, uuid, time | existing rows | already vetted | ≤ 1.100 | Reuse |

The crate drops `gpui_http_client`. Following R16 and R16b, the owning epic appends these rows to the workspace manifest.

##### 4. Meters and rulings

- **NFC-01:** fetches are async; rows decode off the UI thread; reads are capped at 4 in flight.
- **NFC-02:** construction does no blocking I/O.
- **NFC-05:** memory stays window-sized; there is no unbounded buffering.
- **NFC-10:** the generic shell is thin.
- **NFC-11 and NFC-41:** pure Rust with rustls, no libpq or OpenSSL, and everything vendors.
- **NFC-30:** RLS and grants are enforced in the database, and the Provider only maps their errors to `Forbidden`.
- **NFC-31:** the only network contact is the database the Adopter configured.
- **NFC-32 and S1:** credentials are held in memory only and redacted; S2 Drafts never see the config.
- **NFC-40:** Linux and macOS are covered by the same pure-Rust stack.
- **R3/R7b, R8, R19:** covered in §5 and §2.
- **CAP-022:** the constraint→Field mapping.
- **OD-03 and OD-04:** honored as described in §2.

##### 5. Verification

1. `cargo test -p gpui-admin-provider-postgres sql::` runs insta goldens for the translator. They prove values never appear in SQL text and that identifiers containing `"` or `;` are quoted.
2. `tests/conformance.rs` runs `gpui_admin_conformance::run(make)` under `futures::executor::block_on`, which also proves the futures need no tokio context.
   - `make` creates a fresh schema with the `postgres` crate, plus `conformance_widgets (id bigint identity pk, name text not null check (name <> ''), rank bigint, note text)`, and registers it through `PgTable::manual`.
   - The URL comes from `GPUI_ADMIN_TEST_PG_URL`. CI sets `GPUI_ADMIN_REQUIRE_PG=1` so the Linux lane fails rather than skips.
   - Required result: every obligation passes, with `window.cursor` skipped.
3. Live tests against the compose stack:
   - CHECK, NOT NULL, UNIQUE, FK and `RAISE … USING COLUMN` land on the right Field.
   - A role without grants gets `Forbidden`; a wrong password gets `Unauthenticated`; a closed port gets retryable `Transport`.
   - Cancellation: dropping a read over a `pg_sleep` view leaves no active `pg_stat_activity` row within 1 s.
   - R19: the two-binding mismatch is rejected.
   - Redaction: `Debug` output and the error and log text never contain the password.
   - `docker compose stop db`, then `start`: `ping` recovers and the pool drops dead clients.
4. A 10M-row offset and count probe (EXPLAIN ANALYZE) runs on compose and is recorded as evidence.
5. The deferred R7b probe runs the same `make` against a hosted PostgreSQL over TLS.

##### 6. Risks and open sub-questions

- **OFFSET and count(*) cost at 10M rows.** Settled by probe 4. If p95 is over about 1 s, ship the keyset seam or the count memo tuning.
- **Null ordering differs from the mock (contract clarification).** The mock sorts nulls first; PostgreSQL's default of nulls as the largest value is the only order a default B-tree index serves. I propose pinning "nulls sort largest" in conformance and changing the mock (RSK-07). Settled by EXPLAIN on a nullable sort column.
- **Per-row decode faults (contract gap).** `GetListResult` cannot carry the Replica's `DriftError`, so for now one undecodable row fails its whole window, which is in tension with NFC-20. I recommend an additive field, `GetListResult::drifted` with row position, optional id, field and message, as a paired conformance change. Until then the window fails loudly. Settled by a seeded NUMERIC value that overflows `Decimal`.
- **Enum and Json parameters through `query_typed` with casts.** Settled by a live test on `showcase.user_status`.
- **Transaction-mode poolers** (Supavisor :6543, PgBouncer) may not keep session `SET`s. P0 documents session mode; the client-side deadline still applies. Settled by the hosted probe.
- **Patching Json fields.** `FilterValue` has no Json variant. Settled by deciding whether a Text→jsonb cast is acceptable.

##### 7. Rejected alternatives

- **sqlx:** pulls in a large new dependency graph and overlaps the existing `postgres` rows.
- **A blocking `postgres` client on a thread pool:** cannot cancel, and costs one thread per connection.
- **Sharing the HTTP runtime:** couples bindings to each other, and one stuck binding could starve the other.
- **One pipelined client without a pool:** head-of-line blocking, and cancel is unsafe.
- **Named prepared statements:** 2–3 round trips uncached, and they break poolers.
- **A hand-rolled pool:** duplicates the recycle and take logic for very little gain.
- **New derived codec traits in the macros:** a cross-crate change, and the fixture's tuple Records already prove the serde route works.
- **Keyset as the default:** breaks the proportional scrollbar and random jumps that NFC-01 and ADR-006 assume.
- **Generic REST:** already rejected in R8.

##### 8. Sources (all checked 2026-12-10)

- https://crates.io/api/v1/crates/deadpool-postgres — 0.15.0, MIT OR Apache-2.0, MSRV 1.85, dependencies and features.
- https://crates.io/api/v1/crates/deadpool — 0.13.1, MIT OR Apache-2.0, MSRV 1.85.
- https://crates.io/api/v1/crates/tokio-postgres — 0.7.19, MIT OR Apache-2.0, MSRV 1.85.
- https://crates.io/api/v1/crates/tokio-postgres-rustls — 0.14.0, MIT.
- https://crates.io/api/v1/crates/gpui-admin-provider-postgres — does not exist (name free).
- https://www.postgresql.org/docs/17/errcodes-appendix.html — PostgreSQL 17 SQLSTATE names.
- https://www.postgresql.org/docs/17/plpgsql-errors-and-messages.html — `RAISE USING COLUMN`, P0001 default.
- https://www.postgresql.org/docs/17/indexes-ordering.html — B-tree null ordering.
- Local registry sources under `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`:
  - `tokio-postgres-0.7.19/src/client.rs`: `query_typed`, `cancel_token`.
  - `tokio-postgres-0.7.19/src/config.rs`: password redacted in `Debug`.
  - `rust_decimal-1.43.0/Cargo.toml`: `db-tokio-postgres`.
  - `time-0.3.55/src/serde/mod.rs`: human-readable gating.
  - `rustls-0.23.48`: `builder_with_provider`.

### A1 — PostgreSQL Provider: OpenAI Codex designer (gpt-6.2-astra)

##### 1. Decision

Replace `crates/gpui-admin-provider-supabase` with `crates/gpui-admin-provider-postgres`. Use `tokio-postgres` over verified rustls, with lazy, bounded connections per Provider Binding. Declare `RandomAccess`, exact counting, server-side search, and singular conditional updates. Keep `change_feed=false`. Amend ADR-003 to require the injected `HttpClient` for HTTP Providers only, matching the existing `DataProvider` trait documentation. Supersede ADR-008’s PostgREST Provider selection while retaining its compose fixtures for CLI introspection. [Repository at 897f644](https://github.com/SkrOYC/gpui-admin/tree/897f644)

##### 2. Design

**Registration.** The Provider depends only on core’s public contracts among workspace production crates. Its public entry points are `PostgresProvider::new(config, bindings)` and `Bindings::register<R: Resource>(PgResource<R>)`. `Resource::Id` has no serialization bound, `FieldIdent` has no reverse lookup, and the conformance fixture uses tuple Records and payloads. A typed descriptor therefore supplies ordered key fields, ID encoding, column-to-Field lookup, create and previous-value extraction, and Record decoding. Register by Rust `TypeId` within a binding. Resolve the descriptor before dispatch and pass owned wire values to the worker. This preserves generic `DataProvider` signatures and accommodates `Widgets` without fixture-specific production logic.

**Snapshot identity.** Extend PostgreSQL capture to preserve the actual ordered primary key and physical identifiers in machine-readable metadata. Generate descriptors from that capture. Correct derivation’s current `id`/unique/first-field heuristic for PostgreSQL, including tuple IDs for composite keys. Reject ambiguous identity during registration. Each instance fixes its database, schema, and Snapshot namespace. Quote schema, table, and column components independently, doubling embedded quotes. Keep `search_path` restricted to trusted system objects. Identical Resource names in different bindings have distinct descriptors, pools, and Replica identities.

**Execution.** Follow `provider/http.rs` with one lazily started, dedicated current-thread Tokio runtime shared by PostgreSQL instances. GPUI awaits replies. Each binding leases connections exclusively, initially three read slots and one mutation slot, with bounded admission. Drive each connection on Tokio. Proposed defaults are 5 seconds to connect, 8 seconds server `statement_timeout`, and a 10-second end-to-end deadline including admission. Dropping a superseded read removes queued work or requests cancellation on its leased session and retires that session, preventing late cancellation of another operator’s query. Replica generation discard remains authoritative. Dispatched writes settle independently of panel lifetime. [PostgreSQL 17 timeout settings](https://www.postgresql.org/docs/17/runtime-config-client.html)

**Queries.** Compile a closed operator grammar using positional parameters for every value, limit, and offset. AND filters together. OD-03 uses ordinary SQL comparisons, explicit null tests, and membership with SQL null semantics. Empty membership is false. `Contains` performs literal text substring matching. Search ORs escaped, case-insensitive literal substrings across registered readable text fields. Reject unsupported kinds, extensions, and cursor windows with `UnsupportedQuery`. Preserve multi-sort precedence, specify null placement, and append missing primary-key components for deterministic ties. Fetch the bounded page and exact filtered count in one read-only repeatable-read transaction, including for out-of-range pages. Return `next=None`. Preserve decimal values through exact text conversion and checked parsing, and preserve UUID, naive and aware temporal, enum, and JSON types through descriptor codecs. [PostgreSQL 17 comparisons](https://www.postgresql.org/docs/17/functions-comparison.html) · [SELECT](https://www.postgresql.org/docs/17/sql-select.html)

**Mutations.** Create omits server-owned columns and returns the stored projection. For update/delete, lock the visible row by its full key within one transaction. Absence yields `NotFound`. Compare all captured baseline values null-safely against `previous` under the lock. A difference yields `Conflict`, including for an empty patch. Apply only dirty writable fields and return the stored update. `get_many` omits missing IDs. Bulk create commits singular operations independently and reports indexed successes and failures. Bulk update/delete reject before dispatch with `UnsupportedQuery` explaining the missing per-ID baselines (ADR-009, OD-04). Future feed support enters through `SyncProvider` on a separate connection.

**Failures and connectivity.** Map SQLSTATE class `28` to `Unauthenticated`, `42501` to `Forbidden`. For `23502`, `23503`, `23505`, and `23514`, resolve structured column or schema/table/constraint identity against scoped catalog metadata and return `Validation(Vec<(R::Field, String)>)` with safe messages. Use every attributable Field of a composite constraint. Unknown attribution yields sanitized `Provider`. Reserve `Conflict` for a failed baseline. Connection loss and transient unavailability yield retryable `Transport` for reads. Certificate failures are nonretryable. Never replay writes, including after an indeterminate commit. Per binding, the first connectivity failure signals degraded, repeated failed connection probes signal unreachable, and a successful probe restores healthy and marks warm entries stale. Authorization, validation, deliberate cancellation, and slow statements do not prove disconnection. Unreachable bindings retain stale rows and fail writes into preserved-input state (CAP-021/022/064, R11). [PostgreSQL 17 SQLSTATE](https://www.postgresql.org/docs/17/errcodes-appendix.html) · [constraint catalog](https://www.postgresql.org/docs/17/catalog-pg-constraint.html)

##### 3. Dependencies

Checked locked versions and published manifests on **2026-12-10**. Use workspace caret policy and commit the lockfile. Internal core and dev-only conformance are `0.0.1`, MIT, Rust 1.100.0.

| Crate | License | Declared MSRV | Purpose |
|---|---|---|---|
| [tokio-postgres 0.7.19](https://docs.rs/crate/tokio-postgres/0.7.19/source/Cargo.toml) | MIT OR Apache-2.0 | 1.85 | Wire client, typed parameters, cancellation, structured errors |
| [tokio 1.54.1](https://docs.rs/crate/tokio/1.54.1/source/Cargo.toml) | MIT | 1.85 | Runtime, I/O, deadlines, channels |
| [tokio-postgres-rustls 0.14.0](https://docs.rs/crate/tokio-postgres-rustls/0.14.0/source/Cargo.toml) | MIT | Unspecified | `MakeRustlsConnect`, `ring` feature |
| [rustls 0.23.48](https://docs.rs/crate/rustls/0.23.48/source/Cargo.toml) | Apache-2.0 OR ISC OR MIT | 1.71 | Explicit ring configuration and hostname verification |
| [webpki-roots 1.0.12](https://docs.rs/crate/webpki-roots/1.0.12/source/Cargo.toml) | CDLA-Permissive-2.0 | 1.71 | Bundled trust anchors, supplemented by Adopter-supplied CA values |

##### 4. Binding meters and onboarding

Adopter code passes endpoint, credentials, and optional CA values in memory. Require TLS by default, with explicit loopback-only plaintext for compose. Redact configuration, bound-value debug output, nested errors, and server notices. Database grants and row policies enforce permissions. Credentials never enter Snapshots, Drafts, or settings (S1/S2, NFC-30/31/32).

For CAP-060, capture, scaffold, register the generated descriptors, build offline, then launch. R19 uses `showcase` as default and `billing` as a second database with separate credentials and Snapshot module (CAP-048). Object storage remains behind `ObjectStoreProvider`.

##### 5. Verification

Run the R7 pilot through public read, window, filter, update, and typed CHECK-error paths. Linux CI runs `gpui_admin_conformance::run(make)` against compose PostgreSQL 17.7 with a fresh empty Widgets schema per factory instance. Require every applicable obligation to pass and explicitly account for cursor/feed skips. Repeat the identical suite against isolated hosted PostgreSQL before release (R3/R7b).

Probe concurrent stale writers, mixed-null membership, hostile quoted names, cross-binding isolation, cancellation followed by session reuse attempts, lost commit acknowledgments, TLS rejection, and secret canaries at maximum logging. Require locked offline Linux/macOS builds and standalone launch (NFC-11/40/41). R13 requires a clean-container walkthrough under 30 minutes.

##### 6. Risks and open questions

Exact counts and deep offsets may dominate latency. On reference hardware, measure deep jumps and continuous scrolling over 10M rows, 60 fps, ≤1 GB RSS, interactive restoration under 500 ms, and incremental rebuild under 30 seconds (NFC-01/02/05/10). Exercise composite keys, unrepresentable numerics, and hosted certificate chains before claiming coverage. These measurements and live probes remain outstanding.

##### 7. Alternatives rejected

Keyset-only pagination loses proportional random jumps under ADR-006. A shared pipelined session couples cancellation to unrelated requests. Blocking `postgres` adds worker-thread occupancy per active request. PostgREST introduces an HTTP service dependency contrary to R8.

##### 8. Sources

All linked sources were checked **2026-12-10**. PostgreSQL links target version 17. Driver behavior was checked against the locked [tokio-postgres 0.7.19 source](https://docs.rs/crate/tokio-postgres/0.7.19/source/src/) and [TLS adapter 0.14.0 source](https://docs.rs/crate/tokio-postgres-rustls/0.14.0/source/src/lib.rs).

### A2 — temporal and number presentation: Claude Opus designer

#### A2: How temporal and numeric Field values are presented

##### 1. Decision

Use **jiff 1.1.1** for time zones. It is already compiled into the workspace through `gpui-base`/`gpui-component` 0.13.0, whose date picker, calendar and time field use `jiff::civil`. Turn on its `tzdb-bundle-always` feature. The system zoneinfo is still preferred; the embedded IANA 2026f database is only a fallback when a machine has none.

jiff stays a private implementation detail: every public signature keeps the `time` / `rust_decimal` scalar baseline. A new pure module, `gpui-admin-core::present`, does all formatting and parsing through one internal `Presenter` seam:
- At P0 it implements only the `Canonical` policy (ISO-like text, exact decimals, no grouping).
- CAP-015 adds a `SystemLocale` policy behind the same seam later. Call sites do not change.

The other rules:
- **Zone overrides** are declared on `Projection`, so `list`, `show` and form sections all get them, and `show()` keeps its signature.
- **Naive timestamps, dates and times of day** never touch a time zone.
- **Decimals** never touch `f64`.

##### 2. Design

**Placement**
- `crates/gpui-admin-core/src/present/{mod,zone,temporal,decimal,policy}.rs`. It has no dependency on gpui, so it can be tested headless. Core's registry hosts the boot assertions, and Drafts and Deep Links need the same policy-independent canonical text.
- `gpui-admin-ui` uses it from `list/delegate.rs`, through `CellFormatter` and `cell_label`, and from `form/field.rs`, through the parser closures of `FieldMachine<T>`.

**Declaration surface.** This is an additive change to `contracts/resource_builder.md` and `resource/view.rs`. Under policy §3 it needs a migration note and the paired conformance check.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DisplayZone { Machine, Named(&'static str) }   // Named("UTC") allowed
impl<R: Resource> Projection<R> { pub fn in_zone(self, z: DisplayZone) -> Self; pub fn zone(&self) -> DisplayZone /* default Machine */; }
impl<R: Resource> ListBuilder<R> { pub fn display_zone(self, z: DisplayZone) -> Self; } // sugar for the list projection
// .show(Projection::from([F::CreatedAt]).in_zone(DisplayZone::Named("Europe/Madrid")))
```

The Scaffolder generates nothing for zones, because `Machine` is the default and there is nothing to own.

**Runtime types** (sketch; jiff never appears in a public signature):

```rust
pub struct PresentationContext { machine: ResolvedZone, named: HashMap<&'static str, ResolvedZone>, policy: PresentationPolicy, generation: u64 }
pub struct ResolvedZone { /* jiff::tz::TimeZone inside */ label: SharedLabel /* "Europe/Madrid" | "UTC (machine zone unavailable)" */ }
#[non_exhaustive] pub enum PresentationPolicy { Canonical /* P0 */ }   // P1 adds SystemLocale
pub enum ZoneSource { System, Fixed(&'static str) }  // tests inject; no env mutation
impl PresentationContext {
  pub fn boot(src: ZoneSource, declared: impl Iterator<Item=(&str /*res*/, &str /*view*/, DisplayZone)>, policy: PresentationPolicy) -> Result<Self, Vec<BootAssertionError>>;
  pub fn format(&self, v: &FieldValue, zone: DisplayZone, out: &mut String);       // total, never panics
  pub fn parse(&self, kind: FieldKind, raw: &str, zone: DisplayZone) -> Result<FieldValue, ParseIssue>;
  pub fn refresh_machine_zone(&mut self) -> bool; // true → generation bump
}
pub enum ParseIssue { Syntax(String), NonexistentLocalTime{zone: String}, AmbiguousLocalTime{earlier: UtcOffset, later: UtcOffset}, OffsetOnNaive, Inexact /* decimal overflow/underflow */ }
```

`BootAssertionError` gets a new `UnknownDisplayZone { resource, view, zone }` variant, reported through `check_boot_registrations`, so a bad name fails at launch (CAP-402 style).

**How each kind renders under `Canonical`**

| Kind | Cell, Show and Form text | Marking |
|---|---|---|
| TimestampAware | `2026-11-30 01:53:20.123456 +01:00`. The instant is converted to the Projection's zone. The offset is always shown, so two instants inside a DST fold never print the same text. | The column header or field label carries the zone label. The accessible label and tooltip give RFC 9557 `…+01:00[Europe/Madrid]`. |
| TimestampNaive | `2026-11-30 01:53:20` plus a fraction only if it is non-zero, built straight from the `PrimitiveDateTime` fields. | Form: an inline "zone not recorded" hint at entry time (CAP-011). Show label and List header tooltip carry the same note. |
| Date | `2026-11-30`, from `time::Date`. | None |
| Time | `01:53:20[.f]`, from `time::Time`. | None |
| Decimal | `Decimal::to_string()`, which keeps the scale (`10.50` stays `10.50`). | None |
| I32 / I64 / F64 | Plain text; `F64` uses Rust's shortest round-trip form. | None |

Naive, date and time paths call only `time` accessors, so they cannot reach a time zone by construction. Fractions show the full stored precision with trailing zeros trimmed. That makes `parse(format(v)) == v` for every kind, so opening an Edit form and leaving a field alone never changes its value.

**Form input (no silent conversion)**
- `FieldMachine` starts from the baseline value and only reparses after an edit, so a field the Operator never touches keeps its exact value.
- **Aware fields** accept the canonical text or the substrate DatePicker's `civil::DateTime`:
  - An explicit offset or `Z` gives the exact instant.
  - Otherwise the input is resolved in the Projection's zone with `to_ambiguous_zoned_datetime`. An unambiguous time is accepted.
  - A local time that falls in a DST gap is rejected with `NonexistentLocalTime`.
  - A local time that falls in a DST fold is rejected with `AmbiguousLocalTime`. The form then offers two choices, which append the explicit offset. jiff's "compatible" auto-pick is deliberately not used.
  - The result is stored as `OffsetDateTime` carrying the zone's offset at that instant.
- **Naive fields** reject any offset (`OffsetOnNaive`).
- **Drafts** (S2) and Deep Links store the canonical policy-independent text: RFC 9557 for aware values, ISO for civil values, the decimal string. They never store locale-formatted text, so a later change of zone or locale cannot reinterpret a saved value.

**Decimal input.** Canonical grammar is `-?\d+(\.\d+)?`, so exponents, `_` and grouping separators are rejected. Parsing uses `Decimal::from_str_exact`, which fails on overflow or underflow instead of rounding. Nothing goes through `f64`.

**Runtime and threading**
- `boot` runs once, before the first window, on the main thread. It reads the machine zone and resolves every declared name. Measured cost is 0.08–10 ms.
- The context lives in a gpui `Global` behind an `Arc`.
- Formatting runs only inside the delegate's memoized visible-window rebuild, at about 180 ns per cell measured.
- On window activation `refresh_machine_zone` runs (jiff's own cache TTL is 5 minutes). If the zone changed, the generation bumps and the memoized windows rebuild.

**Failure semantics**
- If the machine zone cannot be resolved, render in UTC with the explicit label "UTC (machine zone unavailable)" and log one `warn`. jiff's silent `Etc/Unknown` fallback is not used.
- If an unnamed machine zone (a plain TZif file) is found, the label shows "machine zone" plus the offset.
- If an instant is outside jiff's range, render its RFC 3339 text in the value's own offset with a "(not converted)" marker.
- Formatting is total: no `unwrap` (the library lint already denies it).

**How CAP-015 plugs in.** The internal `trait Presenter` has `format_*` and `parse_*` methods. The zone layer and the exact-digit core are shared by every policy. `SystemLocale` will get the locale from `sys-locale` 0.3.2, which is already locked. Its locale data (ICU4X `icu_decimal` / `icu_datetime` 2.4.0 versus a small embedded CLDR symbol table) is that ticket's ADR. Locale formatting must insert separators into the exact canonical digit string, never into a number. Sorting stays with the Backend.

##### 3. Dependencies

| Crate | Version | License | MSRV | Why | New crate added? |
|---|---|---|---|---|---|
| `jiff` | 1.1.1 | Unlicense OR MIT | 1.85 | Zone detection on all three OSes, IANA database, gap and fold detection. Same major as `gpui-base`, so no duplicate. | No, already locked |
| `jiff-tzdb` | 1.0.0 (via `tzdb-bundle-always`) | Unlicense OR MIT | 1.85 | Embedded database fallback. No build script; the data ships in the crate source, so it vendors. | No, already locked as the Windows platform dependency |

- Core declares `jiff = { version = "1.1.1", features = ["tzdb-bundle-always"] }` behind a default-on core feature, `bundled-tzdb`.
- Nothing else is added: `time`, `rust_decimal` and `sys-locale` are already in the graph.

##### 4. Binding meters and rulings

| Id | How it is met |
|---|---|
| CAP-011 | The kind table, per-Projection `in_zone`, the entry-time naive marker, and the ban on converting naive values. |
| CAP-015 | The policy seam; drafts store canonical text; collation stays with the Backend. |
| NFC-01 | Formatting is O(visible cells) inside the existing memoized window. |
| NFC-02 | Boot zone work is 10 ms or less. |
| NFC-05 | Strings exist only for the visible window. |
| NFC-11 | Nothing is fetched at build time; the bundled database vendors with `cargo vendor`. |
| NFC-41 | Measured: with the system zoneinfo hidden, the unbundled build lost both the machine zone and named zones, while the bundled build resolved both. Cost: +258 KB stripped. |
| NFC-40 | jiff detects the zone through `/etc/localtime` on Linux and macOS (via the "zoneinfo/" path match) and through `GetDynamicTimeZoneInformation` + CLDR mapping on Windows. |
| NFC-31 | No network contact. |
| NFC-30 | Not applicable (presentation is advisory). |
| S1, S2 | No credentials are involved; Drafts hold only canonical value text. |

##### 5. Verification

1. **Core unit and property tests**, with zones injected through `ZoneSource::Fixed`, because edition 2024 makes `env::set_var` unsafe and the workspace forbids unsafe:
   - `parse(format(v)) == v` for every kind in Europe/Madrid, America/Santiago, Asia/Kolkata, Australia/Lord_Howe and Pacific/Chatham.
   - Gap and fold inputs are rejected.
   - Naive values print identically under every machine zone.
   - Decimals: `10.50` is kept, 28-digit values are exact, and `1e3`, `1_000` and overflow are rejected.
2. **Boot test:** `Named("Mars/Olympus")` produces `UnknownDisplayZone`.
3. **Bundled-fallback test:** every declared name resolves against `TimeZoneDatabase::bundled()`. Also run `cargo tree -e features -i jiff@1.1.1` (expect `tzdb-bundle-always`) and `cargo tree -d` (expect no second jiff 1.x).
4. **UI test** (gpui test): the delegate's `cell_text` for a Projection with `in_zone`, and an untouched Edit form producing an empty sparse patch.
5. **Subprocess test:** run `examples/temporal` (R18) with `TZ=Pacific/Chatham`; the header label must read Pacific/Chatham. Run on ubuntu-latest and macos-latest.
6. **Live compose check** (after R9 adds invoices):
   - Write `numeric` and `date` values and read them back equal.
   - Write an aware value entered in Europe/Madrid while the PostgreSQL session `TimeZone` is `Pacific/Chatham`; it must read back as the same instant.
7. **Startup trace:** the span `present.boot` must stay under 15 ms.

##### 6. Risks and open sub-questions

- **Silent rounding by PostgreSQL.** PostgreSQL rounds a value whose scale is larger than the column's declared scale, and `FieldKind::Decimal` does not record precision or scale. To settle it: a compose probe that inserts 10.555 into `numeric(12,2)`, then a decision on capturing scale in a Snapshot format 3 so the form can reject the extra digits.
- **Future jiff major mismatch.** A later ADR-011 refreeze could move `gpui-base` to another jiff major. Add `cargo tree -d` to the refreeze checklist. The cost is a duplicate crate only, since jiff is not in the public API.
- **Stale bundled database.** It matters only where no system zoneinfo exists. Evidence to watch: jiff-tzdb releases.
- **Unused bundle in the CLI.** It may also link into the CLI; check with a size diff of the CLI binary.
- **App-wide zone default.** Whether to add one beyond per-Projection overrides is an operator question; the PRD names only per-Projection.
- **Fold chooser support.** Whether the substrate DatePicker can host the two-choice fold prompt is unchecked; settle it with a prototype in the forms epic.

##### 7. Rejected alternatives

- **ICU4X now:** removed from the bill of materials by the 2026-12-10 ruling, and P0 needs no locale. It stays a candidate behind the seam for CAP-015.
- **`time` alone (with the `local-offset` feature):** it has no IANA database, so named overrides are impossible.
- **`chrono` + `chrono-tz`:** adds a second date-time stack and a compiled-in database with no system preference. Duplicates what jiff already provides.
- **System zoneinfo only, no bundle:** fails NFC-41 on minimal Linux images, as measured.
- **Bundle-only:** stale data forever; jiff already prefers the system database with no extra work.
- **Per-Field zone overrides:** the PRD names Projection. Per-Field can be added later without breaking anything.
- **Zone declared as a `show()` closure:** breaks the contracted `show()` signature for no gain.

##### 8. Sources (all checked 2026-12-10)

- **jiff 1.1.1** (max stable; Unlicense OR MIT; MSRV 1.85): https://crates.io/api/v1/crates/jiff/1.1.1 and https://crates.io/api/v1/crates/jiff. Local source `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/jiff-1.1.1/`:
  - `src/tz/timezone.rs:334-402` (`system` / `try_system`, TZ env, Windows CLDR mapping)
  - `src/tz/db/mod.rs:298` (`from_env`: zoneinfo, then concatenated, then bundled)
  - `src/tz/db/zoneinfo/enabled.rs` (`TZDIR`, `/usr/share/zoneinfo`, `/etc/zoneinfo`)
  - `Cargo.toml` (feature list; `jiff-tzdb-platform` for Windows/wasm only)
  - Docs: https://docs.rs/jiff/1.1.1/jiff/tz/struct.TimeZone.html
- **jiff-tzdb 1.0.0** (IANA 2026f, `tzname.rs`): https://crates.io/api/v1/crates/jiff-tzdb
- **icu_datetime / icu_decimal 2.4.0** (latest, 2026-10-22): https://crates.io/api/v1/crates/icu_datetime and https://crates.io/api/v1/crates/icu_decimal
- **Substrate use of jiff:** `gpui-base-0.13.0/src/calendar.rs`, `gpui-component-0.13.0/src/time/date_picker.rs`. `sys-locale` 0.3.2 (MIT OR Apache-2.0) via `gpui-base-0.13.0/src/layout_direction.rs`.
- **`rust_decimal` 1.43.0:** `Decimal::from_str_exact` at `src/decimal.rs:801`.
- **PostgreSQL 17 numeric rounding:** https://www.postgresql.org/docs/17/datatype-numeric.html
- **Isolated probe** (jiff 1.1.1, time 0.3.55, rust_decimal 1.43.0; Rust 1.100.0; NixOS) at `~/.cache/gpui-admin/a2-jiff-probe/`:
  - `try_system`: 0.08–9.9 ms.
  - Named-zone lookup: 19–150 µs.
  - 178 ns per aware cell.
  - Fold and gap at Europe/Madrid 2026-10-25 and 2026-03-29, 02:30, detected.
  - Stripped size: 775,088 bytes without the bundle, 1,033,176 bytes with it.
  - With the zoneinfo directory hidden by a `bwrap` bind-mount, only the bundled build resolved zones.

### A2 — temporal and number presentation: OpenAI Codex designer (gpt-6.2-astra)

##### 1. Decision

Use Jiff 1.1.1 at the presentation edge to resolve an instant’s offset in the Operator’s machine zone or an Adopter-declared IANA zone. Ship its bundled IANA database on every target. Keep `time` and `rust_decimal` as the application’s scalar types. P0 displays canonical, lossless text. CAP-015 later changes how those same typed components are printed, while zone resolution, form parsing, Provider values, and Backend sort order retain their existing semantics.

##### 2. Design

**Declaration.** Add `Projection<R>::time_zone(self, iana: &'static str) -> Self` in `gpui-admin-core::resource::view`. An Adopter can write `.show(Projection::from([InvoiceField::IssuedAt]).time_zone("America/Santiago"))`. Existing array declarations default to the machine zone. The override applies to every aware Field in that Projection, including nested form Projections. Carry the setting through cloning, equality, and view construction. Use `field_set()` for fetch identity so two displays of the same Fields can share Replica data. Extend the ADR-002 builder contract, its conformance coverage, and the release migration note.

**Resolution.** Put `PresentationContext` in `gpui-admin-ui::presentation`, shared by List, Show, Create, Edit, and Quick Edit. Resolve declared names against `TimeZoneDatabase::bundled()` when composing the UI. Reject an unknown name or `Etc/Unknown` with the Resource, View, and supplied name. For the default, use `TimeZone::try_system()`. Jiff honors `TZ`, inspects `/etc/localtime` on Linux/macOS, and maps the Windows system zone to IANA. Re-resolve identified names against the bundle so Cargo feature unification cannot silently select host rules for them. Honor valid anonymous machine rules, including a copied local TZif file, under the label “machine zone.” If detection fails, display “UTC (machine zone unavailable).” [Jiff zone resolution, 1.1.1](https://github.com/BurntSushi/jiff/tree/eaac039b8afb99d2a774661e63bc4ffac53f27a4/crates/jiff/src/tz)

Resolve machine settings once on a background executor. While pending, show a placeholder for machine-zone instants. Cache immutable resolved zones per presentation context. Format loaded visible cells synchronously without filesystem access. Freeze the resolved context for an open editor, including its Draft restoration metadata.

| Snapshot kind | P0 display and entry |
|---|---|
| `TimestampAware` | Convert checked epoch nanoseconds to a Jiff `Timestamp`, obtain the offset at **that instant**, and apply it with `OffsetDateTime::checked_to_offset`. Show local date, time, numeric offset and zone label. Preserve fractional precision and historical offset seconds. In the labeled zone editor, validate local components against the zone. Reject a spring gap. In a fold, offer both numeric offsets and require a choice for new ambiguous input. Preselect the loaded instant’s actual offset on edit. |
| `TimestampNaive` | Show and edit the `PrimitiveDateTime` calendar and clock components verbatim. Label entry “No time zone declared.” Reject offset-bearing input. |
| `Date` | Show and edit year-month-day only. Label entry “Date only · no time zone declared.” A date never acquires a midnight instant. |
| `Time` | Show and edit clock time with its fraction. Label entry “Time only · no date or zone.” Never supply today’s date. |
| `Decimal` | Display the exact signed digits and stored scale, including trailing zeros. Accept canonical ungrouped decimal text through `Decimal::from_str_exact`, with explicit scale and grammar checks. Reject overflow, excess scale, and inputs requiring rounding. Quick Edit uses the same parser. |

Dispatch from `DerivedResource::field_meta(field).kind` and typed values. Both timestamp kinds can use `Widget::DateTime`, so widget identity alone is insufficient. A null retains its declared kind. Initialize `FieldMachine` with the original typed baseline and a lossless edit buffer. Opening and saving an untouched form emits no sparse patch. Invalid input stays visible and blocks submission. A conversion outside representable bounds gets a field-local diagnostic with the original offset-bearing value.

**CAP-015 seam.** Internally separate `resolve(value, zone)` from `format(resolved, policy)`. The formatter receives calendar components, integer or floating-point values of their actual kind, or exact decimal digits and scale. At P1, expose an application-level presentation policy with system locale as default and `.presentation(PresentationPolicy::Canonical)` as the one-declaration alternative. Localize display only. Focused editors identify their canonical input format. Filtering, mutation payloads, and string collation stay Backend-owned.

##### 3. Dependencies

| Locked crate | License | MSRV | Use |
|---|---|---|---|
| `jiff` 1.1.1 | Unlicense OR MIT | 1.85 | UI dependency with defaults disabled and `std`, `tz-system`, `tzdb-bundle-always` enabled. |
| `jiff-core` 1.1.1 | Unlicense OR MIT | 1.85 | Jiff’s transitive temporal primitives. |
| `jiff-tzdb` 1.0.0 | Unlicense OR MIT | 1.85 | Transitive IANA 2026f bundle. Its compressed zoneinfo payload is 207,040 bytes before executable and index overhead. |
| `time` 0.3.55 | MIT OR Apache-2.0 | 1.88.0 | Existing scalar. Enable `formatting` and `parsing` for canonical UI codecs. |
| `rust_decimal` 1.43.0 | MIT | 1.67.1 | Existing exact scalar and parser. Retain the existing serialization features. |

All five versions appear in `Cargo.lock` at `897f644`. Follow commodity caret-plus-lock policy and R16/R16b for manifest changes. Defer the locale engine and its stack row to the CAP-015 adoption ticket.

##### 4. Binding meters and rulings

The design covers CAP-011, CAP-027 and CAP-028. Embedded named-zone rules support NFC-11, NFC-31, NFC-40 and NFC-41. Viewport-only formatting and background detection target NFC-01/02/05. Keeping formatting out of snapshot generation and Adopter declarations targets NFC-10. Backend validation retains precedence under NFC-30. S1 credentials never enter the formatter. Under S2, a Draft can retain raw temporal input, zone context and fold choice through the ordinary user-only Draft store.

##### 5. Verification

Under R18, drive a MockProvider feature example through public builders, rendered cells, form controls and observed sparse patches. Give List and Show different zones for one Field. In New York’s 2024 autumn fold, `05:30Z` and `06:30Z` must both show `01:30`, with different offsets, and reopen as their respective instants. Reject spring-gap `02:30`. Repeat with unchanged naive, date-only and time-only Fields. Round-trip `9007199254740993.0100`, checking mantissa and scale separately. Verify invalid text survives and sends no patch.

On Linux and macOS, run a native machine-zone probe with `TZ` unset. Separately exercise an invalid `TZ` and run the named-zone test without installed zoneinfo. Require a preseeded `cargo build --frozen` with networking disabled. Under R9/R18, the final PostgreSQL showcase must demonstrate ≥60 fps at 10M Records, ≤1 GB RSS, cold restoration <500 ms and declaration rebuild <30 s.

##### 6. Risks and open questions

Bundled political rules age. Record the IANA release in build evidence and exercise affected transition fixtures on dependency updates. Measure stripped executable size against the same showcase build before adoption. Verify Windows native detection on a non-UTC Windows machine before claiming P1 support. These runtime and performance probes remain unexecuted.

##### 7. Rejected alternatives

System-only zoneinfo makes named overrides depend on installed data. A fixed machine offset gives incorrect results across DST transitions. Adopting ICU4X now commits locale data and packaging before CAP-015 needs them. Replacing public scalars with Jiff types would force Snapshot and Provider migrations for a display operation.

##### 8. Sources

Checked **2026-12-10** against the unpacked locked packages, including manifests, API signatures and bundle bytes. Versioned upstream sources: [Jiff 1.1.1](https://github.com/BurntSushi/jiff/tree/eaac039b8afb99d2a774661e63bc4ffac53f27a4/crates/jiff), [jiff-core 1.1.1](https://docs.rs/crate/jiff-core/1.1.1/source/Cargo.toml), [jiff-tzdb 1.0.0](https://github.com/BurntSushi/jiff/tree/3b1bdf9d787e23ae840cf32e765caac32b7ad8ee/crates/jiff-tzdb), [time 0.3.55](https://docs.rs/time/0.3.55/time/struct.OffsetDateTime.html), [rust_decimal 1.43.0](https://docs.rs/rust_decimal/1.43.0/rust_decimal/struct.Decimal.html).

### A3 — S3-compatible Object Store: Claude Opus designer

#### A3: First-party S3-compatible Object Store

##### 1. Decision

The S3 adapter lives inside `gpui-admin-core` and implements the existing `ObjectStore` port without changing it. It uses our own AWS SigV4 signing (the `AWS4-HMAC-SHA256` Authorization header), built on `ring`, which the workspace already compiles for its rustls provider. It sends requests with the workspace's `reqwest` 0.13 on a dedicated Tokio runtime thread, the same pattern as `provider/http.rs`, and parses S3's XML responses with `quick-xml`. The only crate that is new to the build graph is `quick-xml` (`memchr` is already locked). There is no AWS SDK, no `aws-lc-rs`, and no way for credentials to arrive except as values the Adopter passes in. Signing is checked byte-for-byte against AWS's published S3 SigV4 examples. Behaviour is checked through the port against the compose MinIO on Linux CI, and later by a release-time probe against a hosted S3-compatible service.

##### 2. Design

**Placement**
- The adapter goes in a new module, `crates/gpui-admin-core/src/provider/s3/`, with files `mod.rs`, `sign.rs`, `xml.rs`, `multipart.rs`, `body.rs` and `classify.rs`.
- It sits behind a cargo feature `object-store-s3`, on by default, which the `gpui-admin` facade forwards.
- `RuntimeThread` and `build_reqwest_client` move out of `http.rs` into a crate-private `provider/runtime.rs`. Both adapters reuse them, so TLS and proxy behaviour are identical.
- The port file `provider/object_store.rs` and its contract stay unchanged.
- Dependency direction is unchanged: core does not depend on `gpui-component`, and this code never touches GPUI.

**Key types (sketch)**
```rust
pub struct S3Config { endpoint: Url, region: String, bucket: String,
  addressing: Addressing /* Path | VirtualHosted */, key_prefix: String,
  public_base_url: Option<Url>, allow_http: bool /* default false */,
  multipart_threshold: u64 /*16 MiB*/, part_size: u64 /*8 MiB, grows to fit 10,000 parts*/,
  max_parallel_parts: usize /*4*/, max_attempts: u32 /*3*/, stall_timeout: Duration /*60 s*/,
  max_get_bytes: u64, payload: PayloadSigning /* Sha256 (default) | Unsigned */ }
pub struct S3Credentials { access_key_id: String, secret_access_key: Secret, session_token: Option<Secret> }
pub struct Secret(Box<str>);           // Debug and Display print "[REDACTED]"; no Serialize, Deserialize, Default or from_env
pub struct S3ObjectStore { /* Arc<inner>: client, runtime, ArcSwap-free RwLock<S3Credentials>, ledger, orphan log */ }
impl S3ObjectStore {
  pub fn new(cfg: S3Config, creds: S3Credentials) -> Result<Self, S3BuildError>;
  pub fn set_credentials(&self, creds: S3Credentials);           // STS rotation, value-only (S1)
  pub async fn incomplete_uploads(&self) -> Result<Vec<IncompleteUpload>, ObjectError>; // orphan sweep (RSK, R8)
  pub fn orphans(&self) -> Vec<OrphanRecord>;                    // bounded in-memory log, 256 entries
  pub fn shutdown(&self);
}
#[derive(Debug, thiserror::Error)] pub struct S3ServiceError { status: u16, code: Option<String>, request_id: Option<String> }
```
`S3ServiceError` deliberately drops `Message`, `StringToSign` and `CanonicalRequest`, which a `SignatureDoesNotMatch` response echoes back.

**Object keys and references**
- Keys have the form `{prefix}{resource_key}/{field_name}/{yyyymmdd}/{128-bit random hex}`. Each segment is URI-encoded and the random part comes from `ring::rand::SystemRandom`.
- `record_id` goes into `x-amz-meta-gpui-admin-record` (percent-encoded) rather than the key, because a create may only have a provisional id at upload time.
- Every upload therefore targets a fresh key, which makes PUT and UploadPart idempotent and safe to retry.
- `ObjectRef.key` is the key relative to the bucket. `ObjectRef.url` is `public_base_url` joined with the key, or `None`. A pre-signed URL is never stored.

**Runtime model**
- The store owns one current-thread Tokio runtime on its own OS thread, named `gpui-admin-objects`. It is separate from the HTTP runtime so a large upload never shares a reactor with data-window requests.
- `put` spawns the transfer immediately and returns `UploadHandle::new(fut, progress)`. The future awaits a `oneshot` and owns an `AbortGuard`. It is executor-agnostic, so GPUI's executor can await it.
- SHA-256 of the payload is computed with `spawn_blocking` on that runtime's blocking pool.

**Transfer**
- Payloads at or under the threshold go up as a single signed PUT.
- Larger payloads use multipart upload: Create, then parallel UploadPart with a bounded number in flight, then Complete. Complete's body is parsed even when the status is 200, because S3 can embed an error in a 200 response. Any failure triggers AbortMultipartUpload.
- Bodies are `reqwest::Body::wrap(ProgressBody)`. `ProgressBody` slices the caller's `Arc<[u8]>` with `Bytes::from_owner`, so there are no copies. It reports the exact `SizeHint`, so `Content-Length` is set without needing reqwest's `stream` feature.
- Progress is the bytes completed in finished parts plus the bytes handed to the socket for parts in flight. It can go down after a part is retried, which is the honest value.
- There is no whole-request timeout. A watchdog cancels an attempt when progress stalls for `stall_timeout`, and `read_timeout` covers response reads.

**Retries**
- At most `max_attempts`, with full-jitter exponential backoff (base 200 ms, cap 5 s).
- Retried: connect, timeout and body errors; status 500, 502, 503 or 504; error codes `SlowDown`, `RequestTimeout` and `InternalError`.
- `RequestTimeTooSkewed`: retried once after re-signing with a clock offset taken from the response `Date` header.
- Never retried: any status 401, 403 or 404, and other status 400 responses.

**Failure mapping to `ObjectError`**
| Cause | Result |
|---|---|
| 401 or 403 (`AccessDenied`, `InvalidAccessKeyId`, `SignatureDoesNotMatch`) | `Forbidden`; the S3 error code is logged |
| Retryable failure still failing after the last attempt | `Transport { retryable: true }` |
| TLS or certificate error, bad endpoint, runtime shut down | `Transport { retryable: false }` |
| `NoSuchKey`, `NoSuchBucket`, other 4xx, oversized `get` | `Storage(S3ServiceError or TooLarge)` |
| `delete` gets 204 or 404 | `Ok` (delete is idempotent) |

`Unconfigured` is never produced by this adapter; it belongs to the framework's path for an absent store. Every `reqwest::Error` passes through `.without_url()`.

**Delete guard**
- `delete` refuses, without any network call, any key this instance did not upload in this process.
- It does this through an in-memory ledger of keys it uploaded.
- This enforces the contract rule that `delete` is used only to clean up uncommitted uploads, so a coordinator bug cannot remove a committed object.

**Cancellation and orphans**
- Dropping an unfinished handle aborts the task. A detached cleanup task then runs on the runtime: AbortMultipartUpload if a multipart upload was started, otherwise DeleteObject. The random key makes that delete safe.
- Cleanup failure, runtime shutdown with uploads in flight, or a failed abort produces a `tracing::warn!` on target `gpui_admin_core::object_store::orphan`, with event name `object_store.orphan` and fields bucket, key, upload_id, reason and request_id. The same record goes into the in-memory orphan log.
- The mutation coordinator's own delete failures (BND-09) should use the same target through a shared crate helper, `report_object_orphan`, so BND-14 later has a single source.

##### 3. Dependencies

| Crate | Version | License | MSRV | Why |
|---|---|---|---|---|
| `ring` | 0.17.14, already locked; now a direct dependency of core | Apache-2.0 AND ISC | 1.66.0 | `hmac::HMAC_SHA256`, `digest::SHA256`, `rand`; the same crate as the rustls ring provider, so nothing new is compiled |
| `quick-xml` | 0.42.0, default features (none) | MIT | 1.86 | Pull-parser reads `UploadId`, `Code`, `RequestId` and `Error` roots. Only new crate; 0.41.0 exists only as a build-time dependency of `wayland-scanner` on Linux |
| `bytes` | 1.12.2, locked | MIT | 1.57 | `Bytes::from_owner` for zero-copy part slices |
| `http-body` | 1.1.0, locked | MIT | 1.61 | Implementing `ProgressBody` |
| `reqwest`, `tokio`, `rustls`, `time`, `thiserror`, `tracing` | existing pins | — | — | Unchanged features. `time` builds `x-amz-date` from `OffsetDateTime` fields, so its `formatting` feature is not needed |

Dev-only: `tokio` gains the `io-util` and `macros` features for the scripted fault server.

##### 4. How it meets the binding meters and rulings

- **S1 and NFC-32:** credentials come only through `S3Credentials` values. There is no environment, profile or instance-metadata lookup. `Secret` prints redacted in Debug. Credentials travel only in the `Authorization` and `x-amz-security-token` headers, which `is_secret_header` already classifies as secret (it matches "authorization" and "token"). URLs carry no credentials, and the service error type drops echoed signing material. Nothing is persisted.
- **NFC-31:** the only egress is the configured endpoint. This is the R10 egress rule in `resilience.md`.
- **NFC-04:** all network work runs off the UI thread, and the futures never block the GPUI executor.
- **NFC-05:** uploads never copy the payload. `get` is capped by `max_get_bytes` using `Content-Length`.
- **NFC-11:** the dependencies are registry crates already in, or added to, the committed lockfile. There are no build scripts that reach the network.
- **NFC-41:** pure Rust with no C toolchain needed. `aws-lc-rs` is kept out of the graph.
- **NFC-40:** no platform-specific code.
- **BND-09 and PB-2:** `put` is eager and runs only when the coordinator dispatches it. Drop means cancel plus best-effort cleanup.
- **BND-07:** orphan reporting as described in section 2.
- **CAP-049:** both path-style addressing (MinIO) and virtual-hosted addressing are supported.

##### 5. Verification

1. **SigV4 known answers (unit tests).** Reproduce AWS's documented S3 examples (GET Object with Range, PUT Object `test$file.text`, GET Bucket Lifecycle, List Objects) using `AKIAIOSFODNN7EXAMPLE`. The full Authorization header must match exactly; the GET Object signature is `f0e8bdb8…bdb41`. Add cases for canonical-URI encoding.
2. **XML fixtures.** Initiate result, Error, Complete result, and Complete returning 200 with an embedded Error after leading whitespace.
3. **Scripted fault server** (in-process Tokio listener) driving the port:
   - 503 then 200 is retried and succeeds.
   - 403 maps to `Forbidden` with no retry.
   - A stalled body gives `Transport { retryable: true }`.
   - Skew is handled by re-signing.
   - A Complete error triggers Abort.
   - With `AWS_*` environment variables and `~/.aws` set to bogus values, the Authorization header still carries the passed access key.
4. **Shared port conformance suite.** A generic `object_store::check<S: ObjectStore>` goes into `gpui-admin-conformance` and runs against `MemoryStore` and against S3 on MinIO. It covers:
   - round trip;
   - progress reaching the total;
   - a 20 MiB multipart round trip;
   - drop mid-multipart leaves no object and an empty `incomplete_uploads()`;
   - delete idempotence and refusal of a key this instance did not upload;
   - wrong credentials give `Forbidden`;
   - a capturing tracing subscriber and `Debug` output never contain the secret key or session token.

   Passing this suite also settles the `object_store.meta.yaml` sidecar.
5. **CI.** Compose gains a one-shot step that creates the bucket (Chainguard `minio-client` by digest, `mc mb --ignore-existing`) and a readiness poll.
   - The Linux lane runs suite 4 under the existing no-`SKIPPED` rule.
   - macOS runs 1 to 3.
   - A guard step asserts `cargo tree -p gpui-admin-core -i aws-lc-rs` is empty.
6. **Later:** a release-time live probe runs suite 4 against a hosted S3 service using virtual-hosted addressing and HTTPS, with credentials supplied by environment variables to the test (the R7b pattern).

##### 6. Risks and open sub-questions

- **Our own SigV4 has a subtle bug.** Settled by suite items 1 and 4 plus the hosted probe. If it fails repeatedly, the fallback is `rusty-s3`.
- **The port takes `Arc<[u8]>`, so the whole file sits in memory.** Settle by measuring RSS during a 500 MB upload against NFC-05. If that is too high, a later port change to a streaming source needs an ADR.
- **Progress means "sent to socket", not "acknowledged", and can go down after a retry.** This is a UX ruling for the R6 epic.
- **The record id for creates is provisional at upload time.** Confirm by reading the coordinator's create path when upload-first ordering lands.
- **MinIO has no healthcheck, so CI could be flaky.** The poll loop settles this, judged by CI history.
- **Self-hosted HTTPS with a private CA.** Needs a hook for extra root certificates. Settle with an `rcgen` test.
- **Original filename and `Content-Disposition` are not in the port.** A contract question for CAP-049's UI.
- **`quick-xml` may be compiled twice on Linux.** Settle with `cargo tree -d`; switching to 0.41.0 is acceptable if it unifies.

##### 7. Rejected alternatives

- **`aws-sdk-s3` 1.165.0.** It pulls in about 15 `aws-smithy-*` and `aws-*` crates. Its default HTTPS client is `rustls-aws-lc`, which brings a second crypto provider and a C build. Since 1.69.0 its default checksums break S3-compatible stores unless reconfigured, and it reads the `AWS_REQUEST_CHECKSUM_CALCULATION` environment variable. Upload progress still needs a custom body.
- **`object_store` 0.14.2.** The `aws` feature forces `aws-lc-rs`, and even `aws-base` + `ring` adds `chrono`, `humantime`, `itertools`, `parking_lot`, `rand` 0.10, `hyper` and `crc-fast`. There is no per-upload progress. Its builder has an instance-metadata credential path (169.254.169.254), which is a hazard for NFC-31 and S1.
- **`rusty-s3` 0.12.0** (second choice). It signs only pre-signed query-string URLs, which puts the signature and credential scope in URLs that reqwest error messages print. It adds `jiff`, `instant-xml` and `zeroize`, and is BSD-2-Clause.
- **`rust-s3` 0.39.0.** Bundles environment, profile and instance-metadata credential discovery, and declares no MSRV.
- **`aws-sigv4` 1.7.0.** Brings in the smithy runtime API, types and credential crates to replace about 200 lines of signing that we can verify against AWS's own examples.
- **Using the injected `gpui_http_client` adapter.** `drain_async_body` buffers the whole body (so progress is meaningless), and the 30 s total timeout kills large uploads.
- **A separate crate, `gpui-admin-object-store-s3`.** It would need a public runtime type or a duplicated runtime, and its name is not in the operator's crates.io family list.

##### 8. Sources (all checked 2026-12-10)

- crates.io API (license, MSRV, dependencies, features): [quick-xml 0.42.0](https://crates.io/crates/quick-xml), [rusty-s3 0.12.0](https://crates.io/crates/rusty-s3), [aws-sdk-s3 1.165.0](https://crates.io/crates/aws-sdk-s3) (default features `default-https-client` → `aws-smithy-runtime` → `rustls-aws-lc`, via [aws-smithy-runtime 1.17.0](https://crates.io/crates/aws-smithy-runtime)), [object_store 0.14.2](https://crates.io/crates/object_store), [aws-sigv4 1.7.0](https://crates.io/crates/aws-sigv4), [rust-s3 0.39.0](https://crates.io/crates/rust-s3), [ring 0.17.14](https://crates.io/crates/ring), [http-body 1.1.0](https://crates.io/crates/http-body), [bytes 1.12.2](https://crates.io/crates/bytes)
- [object_store 0.14.2 AmazonS3Builder (instance-metadata endpoint)](https://docs.rs/object_store/0.14.2/object_store/aws/struct.AmazonS3Builder.html)
- [aws-sdk-rust #1240, S3 default integrity change in v1.69.0](https://github.com/awslabs/aws-sdk-rust/issues/1240); [Vector PR #25803](https://github.com/vectordotdev/vector/pull/25803)
- [AWS S3 SigV4 single-chunk examples](https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-header-based-auth.html); [Authorization header](https://docs.aws.amazon.com/AmazonS3/latest/API/sigv4-auth-using-authorization-header.html)
- [S3 multipart limits (10,000 parts, 5 MiB to 5 GiB)](https://docs.aws.amazon.com/AmazonS3/latest/userguide/qfacts.html)
- [CompleteMultipartUpload 200-with-error](https://docs.aws.amazon.com/AmazonS3/latest/API/API_CompleteMultipartUpload.html)
- Local registry: `reqwest-0.13.4/src/async_impl/body.rs` (`Body::wrap` works without the `stream` feature and preserves the exact size hint); `bytes-1.12.2` (`from_owner`); `Cargo.lock` at 897f644 (`ring` 0.17.14, `reqwest` 0.13.5, `memchr` 2.8.4)

### A3 — S3-compatible Object Store: OpenAI Codex designer (gpt-6.2-astra)

##### Decision

Implement the first-party adapter in an opt-in `gpui-admin-object-store-s3` crate. Use header-based AWS Signature Version 4 over the workspace’s reqwest/rustls transport, with `ring` for hashing and signing. Keep the existing `ObjectStore`, `ObjectRef`, and `UploadHandle` signatures. This choice adds no package versions to the current lockfile and gives the adapter explicit control over credentials, destinations, cancellation, and retries. Its principal cost is owning S3 request canonicalization and multipart settlement. Require independent signing vectors and a live MinIO round trip before accepting it.

##### Design

**Placement and configuration.** The adapter depends on `gpui-admin-core`. The showcase or Adopter selects it at composition. Core, the CLI, the UI, and the PostgreSQL Provider acquire no dependency on the adapter. Proposed constructor: `S3Store::new(config: S3Config, credentials: S3Credentials, runtime: IoRuntime) -> Result<S3Store, ConfigError>`. Configuration names one endpoint, bucket, region, optional key prefix, and addressing style. Path style supports compose at `127.0.0.1:9000`. Explicit virtual-host style supports hosted services. Require HTTPS except for explicitly configured loopback HTTP. Reject endpoint userinfo, query, and fragment. The Adopter supplies the access key ID, secret, and optional session token as values.

**Execution.** Extract a narrow, cloneable runtime handle from `core::provider::http` with its existing dedicated Tokio thread and bounded shutdown. Give S3 its own pooled reqwest client on that runtime. The existing GPUI HTTP adapter buffers reader bodies and entire responses. S3 needs bounded response reads, cancellation, disabled redirects and proxies, and explicit retry control. Install the existing ring provider before building the client. `put` schedules work immediately. The future inside `UploadHandle` owns a cancellation guard from construction, including before its first poll. Dropping the handle or a pending `finish()` signals the worker. The worker retains cleanup responsibility until the caller takes the successful result, covering cancellation after server success. GPUI observes atomics and awaits completion. Hashing runs on bounded blocking workers.

**Addressing and transfer.** Allocate a fresh, random 128-bit key under the configured prefix for each logical upload. Replacing a Field cannot overwrite the previous attachment. Return `ObjectRef { key, url: None }`. `get` and `delete` resolve the key against the configured bucket only. Sign the final HTTP method, encoded path and sorted query, host including nondefault port, signed headers, and payload digest. Keep session tokens in sensitive headers. Never serialize signed requests. [AWS SigV4 specification and vectors](https://docs.aws.amazon.com/AmazonS3/latest/developerguide/sig-v4-header-based-auth.html)

Use a single PUT through 8 MiB, including empty input. Above that, initiate multipart, send numbered parts sequentially, retain their opaque ETags, and complete in order. Choose parts of at least 8 MiB, increasing size to fit the 10,000-part limit. Set the Field’s content type on PUT or initiation. Slice `Bytes::from_owner(Arc<[u8]>)` for replayable parts. Report acknowledged payload bytes monotonically, once per part or single PUT. `finish()` alone establishes success and returns byte count and elapsed time. Parse the complete XML response even on HTTP 200. [Multipart limits](https://docs.aws.amazon.com/AmazonS3/latest/userguide/qfacts.html) · [Completion semantics](https://docs.aws.amazon.com/AmazonS3/latest/API/API_CompleteMultipartUpload.html)

**Failure and ownership.** Missing configuration selects reference-as-text for CAP-049, with `Unconfigured` for an explicitly attempted unavailable operation. Map authorization denial and invalid or expired credentials to `Forbidden`, connection loss and timeout to `Transport`, and missing GET keys, malformed XML, and other service failures to `Storage` with sanitized causes. An already absent object satisfies cleanup. Disable implicit HTTP retries. Allow two bounded, backed-off retries for transient GET or identical numbered-part requests. Never automatically replay initiation, completion, or a Record mutation. On cancellation or failure, stop issuing parts, abort known upload IDs, and report uncertain outcomes by key. An ambiguous PUT or completion before Record dispatch can be cleaned up by its unique key. [Abort semantics](https://docs.aws.amazon.com/AmazonS3/latest/API/API_AbortMultipartUpload.html)

BND-09 starts uploads after the Undo Window and dispatches the Record only after **every** attachment succeeds. On upload failure, clean up successful siblings, roll back the overlay, and preserve input for retry or discard. After definite Record rejection, best-effort delete newly uploaded objects. **Amend the contract commentary for a lost Record response.** The Backend may already have committed. Delete only after authoritative reconciliation proves the write did not commit and cannot still commit. Otherwise retain the object and report it as a possible orphan. BND-07 emits a local structured event identifying the key, operation, and sanitized outcome. Cleanup failure never replaces the mutation failure. A crash-time sweep remains a deferred BND-14 obligation.

##### Dependencies

All versions below are already locked. License, MSRV, and purpose follow. Keep commodity caret requirements and the committed lockfile under R16/R16b.

| Crate | License | MSRV | Purpose |
|---|---|---:|---|
| [reqwest 0.13.5](https://docs.rs/crate/reqwest/0.13.5/source/Cargo.toml) | MIT OR Apache-2.0 | 1.85 | HTTP, `rustls-no-provider` |
| [rustls 0.23.48](https://docs.rs/crate/rustls/0.23.48/source/Cargo.toml) | Apache-2.0 OR ISC OR MIT | 1.71 | Existing ring-backed TLS |
| [ring 0.17.14](https://docs.rs/crate/ring/0.17.14/source/Cargo.toml) | Apache-2.0 AND ISC | 1.66 | SHA-256, HMAC, random keys |
| [quick-xml 0.41.0](https://docs.rs/crate/quick-xml/0.41.0/source/Cargo.toml) | MIT | 1.79 | Bounded S3 XML parsing and writing |
| [bytes 1.12.2](https://docs.rs/crate/bytes/1.12.2/source/Cargo.toml) | MIT | 1.57 | Shared payload slices |
| [tokio 1.54.1](https://docs.rs/crate/tokio/1.54.1/source/Cargo.toml) | MIT | 1.85 | Runtime, cancellation, deadlines |
| [time 0.3.55](https://docs.rs/crate/time/0.3.55/source/Cargo.toml) | MIT OR Apache-2.0 | 1.88 | UTC signing timestamp |
| [tracing 0.1.44](https://docs.rs/crate/tracing/0.1.44/source/Cargo.toml) | MIT | 1.65 | Local orphan reports |

##### Binding meters and rulings

S1 and NFC-30/31/32 require value-only, memory-only credentials, server-side authorization, and egress confined to the configured service. Exclude credentials from `Debug`, errors and source chains, tracing, references, and Drafts. S2 remains the Draft subsystem’s responsibility. Lazy initialization keeps storage off the NFC-02 cold-start path. Background transfers support NFC-01/03/04. For NFC-05, bound aggregate admitted bytes before loading files, cap preview downloads while reading, and account for the caller-owned `Arc` and preview cache. Multipart alone cannot bound memory under this port. The optional crate isolates Resource rebuilds for NFC-10. Verify vendored offline builds and packaged binaries for NFC-11/40/41 with ADR-011’s substrate freeze intact.

##### Verification

Linux CI must provision an isolated bucket on the digest-pinned compose MinIO and fail if unreachable. Drive the public port without a GPUI executor. Verify empty, single-part, and multipart byte equality, content type, intermediate progress, drop-before-poll cancellation, cleanup, and denied access. Use a controlled proxy to lose responses and inject HTTP 200 with embedded XML failure. Drive BND-09 through undo, failed second attachment, rejection, and commit followed by lost acknowledgement. Inspect resulting Records, objects, outstanding multipart uploads, and orphan events. Capture verbose logs and network destinations with sentinel credentials and misleading AWS environment settings. Require zero secret matches and zero unexpected destinations.

##### Risks and open questions

Use AWS’s published vectors to settle canonicalization, including escaped paths and signed queries. Later replay the port suite against a hosted TLS endpoint using scoped temporary credentials and virtual-host addressing. On reference hardware measure 60 fps at 10M Records, cold start under 500 ms, RSS at or below 1 GB, and Resource rebuild under 30 seconds. If required attachments exceed the measured admission budget, revisit the `Arc<[u8]>` port with a replayable file source. These measurements and live probes remain unexecuted.

##### Rejected alternatives

The official SDK adds generated service and Smithy runtime dependencies. Its default configuration also requires deliberate replacement of credential discovery. `object_store` 0.13.2 brings reqwest 0.12 alongside 0.13.5. `rusty-s3` 0.10.0 offers multipart actions, but its presigning approach puts credential-bearing material into request URLs, widening the S1 redaction surface. No comparative compile-time result is claimed. [AWS SDK 1.152.0](https://docs.rs/crate/aws-sdk-s3/1.152.0/source/Cargo.toml) · [AWS credential chain](https://docs.aws.amazon.com/sdk-for-rust/latest/dg/credproviders.html) · [object_store manifest](https://docs.rs/crate/object_store/0.13.2/source/Cargo.toml) · [rusty-s3 API](https://docs.rs/crate/rusty-s3/0.10.0)

##### Sources

All linked sources were checked **2026-12-10**. Protocol references cover S3 REST API **2006-03-01**, Signature Version **4**. Dependency metadata was cross-checked against the unpacked locked manifests. Repository evidence is at commit **897f644**.

### A4 — Drafts persistence: Claude Opus designer

#### A4: Drafts persistence engine (BND-15, CAP-025)

##### 1. Decision

Store Drafts as **one versioned JSON file per Draft**, in a new `drafts` module beside the existing layout store in `gpui-admin-ui`, under `dirs::data_local_dir()/<app>/drafts/v1/`. The directory is `0700` and every file is `0600`. Each file is written atomically (temp file, then `sync_all`, then `rename`, then a directory fsync). All writes go through **one dedicated writer thread** that drops superseded writes. Debouncing happens on the GPUI foreground. A file's path is computed from its key: (Provider Binding key, `Resource::KEY`, Record id or pending-creation slot). So restoring one Edit panel reads exactly one file, and cold start does not depend on how many Drafts exist. Each Draft stores the raw input of every dirty Field, verbatim. It also stores the baseline values of those dirty Fields and a per-Field hash of the baseline Record. That is enough to detect Backend drift (CAP-023) and declaration drift without caching whole Records. The design adds **no new dependency**: `std`, `serde_json`, `schemars` and `dirs` cover it.

##### 2. Design

**Placement.**
- `crates/gpui-admin-ui/src/drafts/format.rs`: the persisted types plus a `schemars`-generated `drafts.schema.json`, the same pattern as ADR-010.
- `drafts/engine.rs`: filesystem engine and writer thread. It does not use GPUI, so it can be unit-tested without a window.
- `drafts/controller.rs`: GPUI glue for debounce, restore and the quit flush.
- A private `src/persist.rs` holds the shared atomic-write helper (mode, fsync, rename, directory fsync). `state_store.rs` should adopt it later; today it writes with the default umask (usually `0644`) and does not fsync the directory.

**Key and path.**
```
DraftKey { binding: String /*ResourceDecl::provider_or_default()*/, resource: String /*R::KEY*/,
           target: DraftTarget }
enum DraftTarget { Record(serde_json::Value /*canonical id*/), Create { slot: String } }
path = drafts/v1/<pct(binding)>/<pct(resource)>/{r-<pct(compact_json(id))> | c-<slot>}.json
```
- Record ids above 180 encoded bytes are named by an in-repo FNV-1a-64 hex digest instead. The full key is stored inside the file and checked on load; a mismatch is a collision and the next probe is `~1`, `~2`, and so on.
- **Contract change, stated explicitly:** `Resource::Id` gains `+ serde::Serialize + serde::de::DeserializeOwned` in `crates/gpui-admin-core/src/provider/types.rs`. Every Id in the tree already satisfies it: `u64`, `Uuid` and the composite `(Uuid, Uuid)`. Today Id has no serialization bound. The deep-link `<record-id>` segment needs the same encoding, so this is one shared change rather than a special case for Drafts.
- Create slots look like `<unix_ms>-<pid>-<counter>`. The `create:<resource>` panel keeps its slot in `LeafPanelBody.state`, so restoring the Workspace reconnects the panel to its Draft.

**File format (v1).**
```
DraftFile { format_version: u32, key: DraftKey, created_ms: u64, updated_ms: u64,
  phase: Active | Submitted { at_ms },
  decl_fp: String,                                  // hash of ordered (field name, widget id) of the form
  fields:  Vec<DraftField { name, widget: String, raw: String }>,   // dirty Fields only
  base: Option<Base { field_hashes: BTreeMap<name, u64>,           // every Field of the baseline Record
                      dirty_values: BTreeMap<name, serde_json::Value> }>, // baseline values of dirty Fields only
  orphans: Vec<DraftField> }                       // carried forward, never silently dropped
```
- `raw` is `FieldMachine::raw()`. That makes restore verbatim by construction, including input that fails parsing or a rule: `set_raw` keeps the raw text and re-runs parse and rules.
- The hashes are FNV-1a-64 over `serde_json` of each Field. I wrote it in-repo because `std::hash::DefaultHasher` is not stable across releases, so its output cannot be persisted. Golden test vectors pin it.

**Excluded by construction (S2, NFC-32).** Fields with the `Widget::Password` widget never reach `DraftField`. There is also a new builder opt-out, `FieldBuilder::no_draft()`, for columns such as `api_key`. This is an additive change to the `resource_builder` contract. File and image fields persist only the chosen local path, never bytes.

**Runtime model.**
- `DraftStore` is a GPUI `Global` with an `Arc` inside, shared by every window of the process.
- `claim(key) -> Result<DraftLease, AlreadyOpen>` allows only one live Edit panel to write a given key, which fits the planned `RecordKey -> PanelId` focus map.
- Each keystroke replaces the form's `Option<Task<()>>` with a new task that waits `background_executor().timer(500 ms)`; dropping the old task cancels it. A form that keeps changing is still written at least every **2 s**.
- When the timer fires, serialization runs on the foreground (a few KB) and is sent over a `std::sync::mpsc` channel to the `gpui-admin-drafts` thread. That thread keeps only the newest generation per key. Puts and deletes for one key are applied in order, so a stale rename can never land after a newer write.
- **Quit flush:** `on_app_quit` sends all pending writes with fsync skipped (`rename` alone survives a process exit) and waits up to 150 ms. GPUI gives quit handlers 200 ms (`SHUTDOWN_TIMEOUT`).
- A crash loses at most 2 s of input.

**Restore.**
- Mounting an Edit panel issues `load(key)` on the background executor. That is one file read, and it finishes before the Record fetch the form needs anyway.
- The form baseline is the **fresh** Record. Draft raws are applied on top, which keeps ADR-009's `previous` correct.
- **Backend drift (CAP-023):** compare `field_hashes` with the fresh Record. Any difference raises the non-blocking warning. For dirty Fields the warning can show three values: base, current, and the Operator's draft. For other Fields it names them as "changed".
- If the Backend cannot be reached, the Draft is still restored, with "not yet verified"; the check runs when connectivity returns.
- **Declaration drift** (only when `decl_fp` differs), per Field resolved by name through `decl.fields()`:
  - Same widget: restore normally.
  - Widget changed: restore the raw text anyway and flag the Field. The parser now decides, and a parse failure still keeps the text.
  - Field gone: move it to `orphans` and show it as a read-only, copyable "unrestorable input" block on the form.
  - Resource or binding no longer registered: the Draft goes to a "Recovered Drafts" list, built from a background scan after the first frame.

**Clearing.**
- **Discard** deletes at once.
- **Save** writes `phase: Submitted`, flushed immediately with no debounce, when the Pending Change is staged.
- The Draft is deleted on settlement `Ok`. Undo returns it to `Active`.
- **Rejection** keeps it, which makes NFC-21 hold across crashes too.
- **Crash while `Submitted`:** on relaunch, if every draft raw already equals fresh truth, the Draft is deleted silently ("your save landed"). Otherwise it is restored with a notice.
- **Deviation, stated explicitly:** the mutation-lifecycle flow says the clear "happens as those acts begin". I read CAP-025's "clears only on confirmed save" as confirmation from the Backend. Clearing at staging would lose typed work if the app crashed inside the Undo Window. If you reject this, the fallback complies with the flow: delete at staging.

**Failure semantics.**
- A failed write logs a warning (key only, never values) and never blocks typing.
- A Draft for a deleted Record is dropped at restore. The notice still holds the raw values, so the Operator can copy them.
- Format version newer than this build: the file is left untouched and listed as "from a newer version". A downgraded app must not destroy a newer app's Drafts.
- Older version: migrated in the loader on a `Value`, then rewritten.
- Unparseable: renamed to `*.corrupt-<ms>` and listed, never deleted.
- There is no time-based expiry, because CAP-025 allows clearing only on save or discard.
- Garbage collection removes stale `*.tmp.<pid>` files and empty directories. It runs only in the process that holds `drafts/.lock` (`std::fs::File::try_lock`, stable since Rust 1.89), which keeps two app instances safe from each other. Two instances editing the same Record means the last rename wins; files are never torn.

**Permissions.**
- Unix (Linux and macOS): `DirBuilderExt::mode(0o700)`, plus a `set_permissions` that tightens an existing `drafts/` directory. Files use `OpenOptionsExt::mode(0o600)` and an explicit `set_permissions` on the temp file before writing.
- macOS durability: `sync_all` maps to `F_FULLFSYNC`.
- Windows (P1): `%LOCALAPPDATA%` (`data_local_dir`, which does not roam) inherits a user-only ACL. This is unverified (see section 6).
- `data_local_dir` rather than `config_dir`: Drafts are local data, and config directories are more often synced or backed up.

##### 3. Dependencies

There are no new crates and no manifest changes. The work reuses `serde`/`serde_json` (format), `schemars` (the schema file), `dirs` 7.0.0 (`data_local_dir`, already pinned) and `std` (mode bits, `sync_all`, `rename`, `File::try_lock`, `mpsc`, threads). This matters because only a dependency-baseline epic may edit manifests (guidelines).

##### 4. Meters and rulings

- **CAP-025:**
  - Debounced writes: 500 ms idle, 2 s maximum.
  - Verbatim restore of raw input.
  - Cleared only on save or discard. "Save" means Backend-confirmed, per the stated deviation.
  - Drafts never reach the Provider Gateway; nothing in the module imports a Provider.
- **CAP-023:** drift is shown on restore through the per-Field hashes.
- **S2 / NFC-32:**
  - Plaintext under the per-user directory, `0700`/`0600`.
  - Password and `no_draft` Fields are excluded by type.
  - Deleted on save or discard.
  - The format leaves a `phase` and version slot for an encryption opt-in later.
- **S1:** the module has no access to credentials, and logs carry only keys.
- **NFC-02:** the restore path costs one read per open Edit panel; the scan runs after the first frame.
- **NFC-05:** memory is only the pending generations.
- **NFC-31:** local input/output only.
- **NFC-40:** Linux and macOS behave the same through the Unix permission extensions.
- **NFC-21:** strengthened by the `Submitted` phase.
- **NFC-22 / RSK-08:** restore is total and never crashes or drops data.

##### 5. Verification

All of the following run through public interfaces, under `cargo test -p gpui-admin-ui drafts::` on both CI lanes.

1. **Round-trip:** raws that fail parsing and rules, Unicode, `Decimal`, composite ids.
2. **Golden v1 fixture files**, plus the generated schema checked equal to the committed one.
3. **Torn-write test:** the test binary re-runs itself as a child that rewrites one Draft in a loop and is `SIGKILL`ed. The parent asserts the file always parses as one complete generation.
4. **Unix permissions:** mode is `0o600` for files and `0o700` for the directory, including when a pre-existing `0755` directory was there first.
5. **Secret sentinel:** a value typed into a Password Field and into a `no_draft` Field never appears in the file bytes.
6. **Drift fixtures:** declaration {a, b, c} changed to {a, c′, d} gives: a restored, c flagged with its raw kept, b orphaned. A changed Backend Record gives the warning naming the changed Fields.
7. **Headless `gpui::test`** using `advance_clock`:
   - 20 keystrokes in 400 ms produce one write.
   - 5 s of continuous typing produces at least 2 writes.
   - Quit flushes pending writes.
   - Settlement `Ok` deletes the Draft; a rejection keeps it.
8. **Scale:** 1,000 Drafts across 200 Resource directories; `load(key)` stays under 5 ms.
9. **Live, on the Linux showcase:** edit, `kill -9`, relaunch. The Draft comes back verbatim, and `stat -c %a` shows `600`.

##### 6. Risks and open questions

- **Does `F_FULLFSYNC` on a directory fd work on APFS?** Settle it with a macOS-lane test that asserts the directory fsync returns `Ok`. If it does not, accept `EINVAL` and rely on APFS metadata ordering.
- **Clear at staging or at settlement?** The operator should rule, using the CAP-025 wording and the crash-in-Undo-Window case above.
- **Duplicate creates:** a Create Draft left `Submitted` by a crash cannot be checked against the Backend, so saving it again may create a duplicate. Settle with a decision on whether the notice is enough or Create Drafts need an idempotency hint.
- **Windows ACL:** needs `icacls` output on the P1 Windows lane. An explicit DACL would need `windows-sys`.
- **Large rich text** (hundreds of KB) means a whole-file rewrite each time. Settle with a benchmark of 1 MB raw writes against frame time; writes are already off the UI thread.
- **Pinned toolchain not checked:** I verified `sync_all` and `F_FULLFSYNC` in the std source of rustc 1.98.0, not the pinned 1.100.0. Check again on 1.100.0.

##### 7. Alternatives rejected

- **One file for all Drafts:** every debounced write would rewrite and fsync every Draft (MBs with rich text). Damage or a version problem would hit all Drafts at once, and cold start would parse everything.
- **Putting Drafts inside `workspaces.json`:** it couples Draft lifetime to layout saves and puts Record data in the config directory.
- **SQLite via `rusqlite` 0.44.0:** bundled C build (a burden for hermetic builds), extra `-wal`/`-shm` files whose permissions also need handling, and too heavy for a few hundred small documents.
- **`redb` 5.0.1:** a new dependency with an opaque format. Its changelog shows incompatible format or encoding changes in 2.0, 3.0 and 5.0, which would become migrations we own. It also locks out a second process.
- **`tempfile`, `atomic-write-file`, a `sha2` digest:** `std` and a 10-line FNV cover all of it.

##### 8. Sources (all checked 2026-12-10)

- redb 5.0.1 (MIT OR Apache-2.0, MSRV 1.90): https://crates.io/api/v1/crates/redb
- redb format history: https://raw.githubusercontent.com/cberner/redb/master/CHANGELOG.md (master)
- rusqlite 0.44.0 (MIT, MSRV 1.89.0): https://crates.io/api/v1/crates/rusqlite
- `sync_all` maps to `F_FULLFSYNC` on Apple: https://github.com/rust-lang/rust/blob/master/library/std/src/sys/fs/unix.rs (checked in std 1.98.0)
- `File::try_lock` stable since 1.89.0: https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock
- `dirs` 7.0.0 `data_local_dir`: https://docs.rs/dirs/7.0.0/dirs/fn.data_local_dir.html
- gpui-pre 0.3.16 (`SHUTDOWN_TIMEOUT` = 200 ms, `timer`, `background_spawn`, `advance_clock`, `on_app_quit`): https://crates.io/crates/gpui-pre/0.3.16 (read in the local registry source)

### A4 — Drafts persistence: OpenAI Codex designer (gpt-6.2-astra)

##### 1. Decision

Store **one versioned JSON file per Draft**, addressed directly by its identity. Extend BND-15 with a Draft store alongside `LayoutStore`. Keep Draft bodies out of `workspaces.json` so restoring a Workspace never requires reading every Draft, and a failed write affects only one edit. One process-wide coordinator owns writes for all windows. The recovery point is the last acknowledged disk write. A clean quit flushes pending edits, while a crash can lose input still inside the debounce or an unfinished write.

##### 2. Design

**Identity and placement.** Put `DraftStore` and its generated `draft.schema.json` in `gpui-admin-ui`, with storage logic in `state_store/draft.rs` and `FieldMachine` capture and replay in `form/draft.rs`. Use `DraftKey { binding, resource, target }`, where `binding` is the resolved stable Provider Binding name, `resource` is `Resource::KEY`, and `target` is `Record(canonical_id)` or `Create`. Choose one resumable creation slot per binding and Resource. Opening the same key from another window focuses its existing editor. Generate a tagged, lossless ID codec alongside the Resource declaration. `Resource::Id` currently promises neither serialization nor stable `Debug` output. This adds a declaration adapter without changing the Provider mutation contract.

Use `<config_dir>/<app>/drafts/<sha256>.json`. Hash a versioned, length-prefixed encoding of the key. Verify the embedded key before applying or replacing a file. Stable filenames avoid path traversal, filename-length dependence on Record IDs, and a separate index.

**Payload.** `DraftV1 { key, declaration_signature, base_fields, edits }`. Use snapshot-canonical Field names throughout. Each edit stores its widget codec version, exact raw input or tagged selection, and original typed baseline where applicable. Preserve whitespace, null versus empty, invalid input, and exact decimal spelling. Track raw edits independently of `FieldMachine::is_dirty()`, which compares parsed values and would miss `1.00` replacing `1.0`. Replay through current parsers and validators. Compute the ADR-009 sparse patch from typed dirty Fields only. File inputs retain a local selection descriptor and request reselection if the file disappears.

**Drift.** Capture a digest per observable, Draft-eligible Field from confirmed Replica truth when editing begins, including untouched Fields. Use a specified canonical typed encoding with distinct null and absent tags. This lets “View changes” name the changed Fields and show current values without saving a wholesale Record. Compare against fresh confirmed truth on restore and on subsequent Replica notifications, excluding optimistic overlays. Restore raw input immediately offline and show that comparison is pending. Once truth arrives, show the CAP-023 warning without interrupting editing. On an explicit save after restore, use the fetched complete Record as ADR-009 `previous`, with the reviewed sparse edits. A definitive Backend deletion drops the Draft with notice, as the mutation flow specifies. A timeout, denial, or cache miss retains it.

**Evolution.** Fingerprint the persisted Field names, types, nullability, widget codecs, sensitivity, and declaration revision for custom semantics. Compare declaration drift separately from value drift. Restore compatible Fields, initialize added Fields normally, and present removed or incompatible edits as read-only recovery entries excluded from submission. Keep those entries across subsequent writes until explicitly resolved. Re-evaluate sensitivity before displaying recovered data. Migrate known envelope versions stepwise. Preserve an unreadable or newer file in place, report it, and prevent automatic overwrite.

**Writes and clears.** The coordinator exposes `load(key)`, `schedule(lease, snapshot)`, `flush(lease)`, and `clear(lease)`, with asynchronous completion for disk operations. A dedicated filesystem worker coalesces the latest snapshot per active key. Start with 300 ms after the last edit and a two-second maximum scheduling delay during continuous typing. Flush on panel close and orderly quit. A generation on the editor lease fences stale callbacks. Clear invalidates the lease, cancels queued snapshots, and orders deletion after any write already underway. Confirmed save clears as the validated submission enters the mutation lifecycle. That lifecycle owns retryable input after rejection (NFC-21). Explicit discard also clears. No age-based eviction.

Create private directories and same-directory temporary files with modes `0700` and `0600` from creation on Linux/macOS. Require a trusted user-owned directory, reject symlinks and unsafe existing permissions, and create temporary files exclusively. Write, sync the file, rename over the target, then sync the containing directory before acknowledging. Sync directory creation and deletion as well. Remove abandoned temporary files after establishing exclusive writer ownership. Write or unlink failure keeps input available, reports the failed operation without payloads, and permits retry. Windows P1 requires a verified current-user-only DACL and replacement/deletion recovery tests before enabling persistence there.

##### 3. Dependencies

Only `sha2` becomes a new direct dependency. It already appears in the specified commit’s lockfile. Exact versions below are for `897f644`. The interview addendum records a subsequent dependency refresh, including `dirs` 7.

| Crate | Locked version | License | MSRV | Use |
|---|---:|---|---|---|
| serde | 1.0.228 | MIT OR Apache-2.0 | 1.56 | Typed envelope |
| serde_json | 1.0.150 | MIT OR Apache-2.0 | 1.71 | JSON codec |
| schemars | 1.2.1 | MIT | 1.74 | Generated schema |
| dirs | 6.0.0 | MIT OR Apache-2.0 | 1.13 per README for target platforms, undeclared in manifest | Existing config root |
| sha2 | 0.11.0 | MIT OR Apache-2.0 | 1.85 | Stable key and Field digests |

##### 4. Binding meters and rulings

CAP-025 and NFC-22 share a restore path through the reopened Edit panel. Only mounted editors load Drafts, asynchronously, keeping hundreds of unrelated files outside NFC-02 startup and NFC-01 scrolling. Coalescing bounds queued snapshots by active editors (NFC-05). Existing locked dependencies support NFC-10, NFC-11, and NFC-41. Draft writes are local and never invoke a Provider. Backend authorization and rejection remain authoritative (NFC-30, NFC-31).

For S1, S2, and NFC-32, serialize only explicitly Draft-eligible editor data. Exclude credential handles, password or secret Fields, signed object URLs, and unclassified custom widgets from raw values, baselines, digests, and diagnostics. Mark memory-only inputs in the form. Plaintext protection relies on user-only access. P0 verification covers both Linux and macOS (NFC-40).

##### 5. Verification

Run an R18 feature example against `MockProvider` on both P0 CI lanes. Type an invalid value and `1.00`, await persistence, kill the process, change an untouched Backend Field, and reopen. Require exact raw text, a non-blocking warning naming that Field, and zero mutation calls until confirmed save. Exercise two bindings with identical IDs, two windows opening one key, offline restore, schema removal, save/discard racing debounce, and rejected submission recovery.

Kill a child writer around replacement and deletion. Reopening must yield a complete previous or new generation, and an acknowledged clear must stay cleared. Inject write failures, inspect permissions, and search files and captured diagnostics for credential canaries. On reference hardware, seed 1,000 Drafts across 200 Resources and measure maximum cold start **under 500 ms** excluding Backend latency. Verify 60 fps and ≤1 GB RSS during 10M-Record browsing with an active writer, plus a locked offline build and incremental rebuild under 30 seconds. These are proposed acceptance checks.

##### 6. Risks and open questions

- A binding name reused for another database could revive unrelated input. Test environment switching and require a stable, non-secret deployment namespace where rebinding is supported.
- Filesystem durability and debounce latency need measurement on both P0 platforms. Process-kill tests establish application-crash behavior. Power-loss claims require filesystem fault testing.
- Custom codecs and sensitivity changes need upgrade fixtures proving lossless recovery and removal of newly classified secrets from disk.

##### 7. Rejected alternatives

A single JSON file rewrites unrelated Drafts on each flush and couples their recovery. An embedded database adds schema, locking, and packaging work for a workload consisting of single-key reads, replacements, and deletes. Persisting only the sparse patch loses invalid input and misses changes to untouched Fields.

##### 8. Sources

Package manifests and `dirs` README checked against unpacked sources on **2026-12-10**. [serde 1.0.228](https://docs.rs/crate/serde/1.0.228/source/Cargo.toml), [serde_json 1.0.150](https://docs.rs/crate/serde_json/1.0.150/source/Cargo.toml), [schemars 1.2.1](https://docs.rs/crate/schemars/1.2.1/source/Cargo.toml), [dirs 6.0.0](https://docs.rs/crate/dirs/6.0.0/source/README.md), [sha2 0.11.0](https://docs.rs/crate/sha2/0.11.0/source/Cargo.toml).

### A5 — Adopter composition API: Claude Opus designer

#### A5: How an Adopter composes and runs an admin application

##### 1. Decision

Adopters compose an application with a **value-typed builder**. A trait-based app definition and a macro were both rejected. The entry point is `AdminApp::builder(identity)`. It is followed by fluent calls, then `build()`, which does no I/O and returns `Result<AdminApp, BootError>` after every boot assertion has run. `AdminApp::run()` then owns the GPUI application. Each Provider Binding is a scoped closure: `bind(Binding::of::<Namespace>(provider), |b| b.resource(decl))`. Inside that closure the Provider type `P` and each Resource `R` are both known statically, so `(R, P)` is monomorphized there and erased into a private per-Resource runtime. This is required because `DataProvider` is generic per method and never `dyn` (ADR-003).

A typed Snapshot namespace marker, emitted by the derivation macros, makes it a compile error to bind a Resource to the wrong Provider. The builder lives in `gpui-admin-ui::app`, beside the R5 shell it mounts. The `gpui-admin` facade stays re-exports only.

##### 2. Design

**Placement**
- **`gpui-admin-core::derived`:** adds `trait SnapshotNamespace { const KEY: &'static str; }`, `enum DefaultNamespace {}`, and an associated type `DerivedResource::Namespace`.
- **`gpui-admin-macros`:** `#[snapshot(binding = "billing")]` emits `pub enum Namespace {}` and its impl. A default binding re-exports `DefaultNamespace`. A non-default `#[resource_snapshot]` requires a `namespace = path` argument.
- **`gpui-admin-core`:** a new `Secret<T>` type whose `Debug` and `Display` print `[REDACTED]`, which is zeroized on drop, and which exposes its value through `expose()`.
- **`gpui-admin-ui::app`:** the builder, the boot sweep, and the runner, under `#[deny(missing_docs)]`.

**Sketch**
```rust
pub struct AdminApp;            // built, validated; Debug shows binding keys + type names only
pub struct AppBuilder;          // non-generic; all config #[non_exhaustive]
impl AdminApp { pub fn builder(id: AppIdentity) -> AppBuilder;
  pub fn run(self) -> Result<(), RunError>;            // main thread; blocks until quit
  pub fn report(&self) -> &BootReport; }               // effective config, UNVERIFIED relations
impl AppBuilder {
  pub fn bind<P: DataProvider, N: SnapshotNamespace>(self, b: Binding<P, N>,
      scope: impl FnOnce(BindingScope<P, N>) -> BindingScope<P, N>) -> Self;
  pub fn object_store(self, s: impl ObjectStore) -> Self;      // absent => reference-as-text
  pub fn deep_link_scheme(self, scheme: &'static str) -> Self; // absent => links disabled
  pub fn sidebar(self, f: impl FnOnce(SidebarBuilder) -> SidebarBuilder) -> Self;
  pub fn undo_window(self, d: Duration) -> Self;               // default DEFAULT_UNDO_WINDOW (5 s)
  pub fn local_state(self, s: LocalState) -> Self;
  pub fn on_ready(self, f: impl FnOnce(&ReadyInfo) + 'static) -> Self;
  pub fn build(self) -> Result<AdminApp, BootError>; }
impl<P, N> BindingScope<P, N> {
  pub fn resource<R: DerivedResource<Namespace = N>>(self, d: ResourceDecl<R>) -> Self; }
pub struct Binding<P, N = DefaultNamespace>;  // Binding::of::<N>(p)
pub struct LocalState { pub layouts: StateLocation, pub drafts: StateLocation } // non_exhaustive
pub enum StateLocation { Platform, Dir(PathBuf), Memory }                       // non_exhaustive
pub struct BootError { pub issues: Vec<BootIssue> }  // #[non_exhaustive] enum BootIssue
```
The sidebar API takes typed entries: `section("Billing", |s| s.entry::<Invoice>())` and `.hidden::<TicketTag>()`.

**Adopter `main.rs` (30-minute path)**
```rust
use gpui_admin::prelude::*;
mod schema; mod admin;                     // `gpui-admin snapshot` / `scaffold` output
fn app(db: Secret<String>) -> AppBuilder {
    AdminApp::builder(AppIdentity::new("com.acme.admin", "Acme Admin"))
        .undo_window(Duration::from_secs(5))        // starter materializes every default
        .local_state(LocalState::platform_dirs())
        .deep_link_scheme("acme-admin")
        .bind(Binding::of::<schema::Namespace>(PostgresProvider::new(db)), |b| b
            .resource(admin::users()).resource(admin::organizations()))
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Ok(app(Secret::new(std::env::var("DATABASE_URL")?)).build()?.run()?)
}
#[test] fn boots() { app(Secret::new("postgres://unused".into())).build().unwrap(); }
```
`PostgresProvider` and its crate name are placeholders until the Provider ADR settles them.

**Boot sweep in `build()`**
- It collects every issue in deterministic order and never panics. The existing `assert_valid` and `assert_boot_registrations` are not used on this path.
- It runs the existing checks: `ResourceDecl::validate`, `resource::RegistrationSet::validate` and `registry::assert::check_boot_registrations`. The Adopter never sees either `RegistrationSet`.
- It adds composition checks:
  - a namespace bound twice;
  - a `.provider("x")` string that differs from `R::Namespace::KEY`;
  - an invalid AppId;
  - an RFC 3986 scheme-grammar violation, or a reserved scheme (`http`, `https`, `file`, `mailto`);
  - a sidebar entry that is not registered, listed twice, or a registered Resource that is neither listed nor hidden;
  - zero Resources;
  - a platform state directory that cannot be resolved.
- Derived panel kinds `list:<key>`, `edit:<key>`, `show:<key>` and `create:<key>` enter the uniqueness check. These kinds become a persisted-format contract.
- `BootError`'s `Display` (and `Debug`) prints a numbered list with `help:` lines. `run()` also mirrors the errors to `tracing::error`. No window opens when the sweep fails.

**Runtime model**
- `run()` loads the layout synchronously; the file is a few KB, and a failure falls back to the default layout (Policy §5).
- It then calls `gpui_platform::application().run(...)`, which in turn calls `set_app_identity`, then `gpui_component::init`, then registers panel factories, then opens the window with `app_id` and a title. That also fixes the empty title and window class seen in the tracer.
- It mounts the shell and fires `on_ready` from `Window::on_next_frame`.
- Replicas and mutation coordinators are created lazily when a panel first mounts, so boot memory stays flat.
- Providers do no I/O before the first window demand. Each Provider owns its own runtime thread (ADR-003).
- `on_app_quit` saves the layout, flushes Drafts, drops replicas, and then drops Providers.
- The framework reads no environment variables of its own. The tracer's `GPUI_ADMIN_LAYOUT_PATH` moves into example code.

**What the facade exposes**
- **`prelude`:** the app types above, `resource`, `ResourceDecl`, `Widget`, `FieldRule`, `SortDir`, `Secret`, `DefaultNamespace`, `Duration`, and the macros `snapshot`, `resource_snapshot` and `check_drift`. No traits with methods are in the prelude, to avoid the glob-import hazard.
- **Modules:** `resource`, `provider` (for Provider authors), `app`, and `serde`/`uuid`/`time`/`rust_decimal`, which are already public dependencies through `FilterValue`.
- **Macro glue:** a `#[doc(hidden)] __private` module. The macros' default `core` path changes from `::gpui_admin_core` to `::gpui_admin::__private::core`. Workspace-internal users pass `core = ::gpui_admin_core`.
- **Not exposed:** the replica, mutation, list, form and state_store internals, the conformance crate, and the first-party Provider. The Provider is a separate crate with no privileges.
- An embedding hook, `install(self, cx: &mut gpui::App)`, would sit behind an opt-in feature `substrate-embedding` and follow the ADR-011 freeze.

**SemVer stance**
- The workspace is at 0.0.1, and Cargo treats every 0.0.z bump as breaking. The first publish should be 0.1.0, after which a change in y is the breaking unit (as the README states).
- This composition surface joins the Provider contract and the builder as compatibility-critical. Any break ships with a migration note and an updated starter fixture.
- The surface can grow by addition only, because every config struct and enum is `#[non_exhaustive]` and the per-Resource runtime trait is private:
  - **CAP-053:** `Binding<P, N, A = NoAuth>::auth(a)`, which adds a defaulted type parameter (minor), plus `AppBuilder::session(...)`.
  - **CAP-054:** consumes `AuthProvider::permission_hints`, which already exists.
  - **CAP-057:** `ResourceBuilder::action(...)`, mounted automatically by the erased runtime.
  - **CAP-506:** wires `Application::on_open_urls` to the scheme that is already declared.

##### 3. Dependencies

No new crate enters `Cargo.lock`.
- **`zeroize` 1.9.2** (Apache-2.0 OR MIT, MSRV 1.85): a direct dependency of core, for `Secret`. It is already locked transitively through rustls.
- **`gpui_platform` (`gpui-pre-platform` =0.3.16):** an existing workspace row, added to the ui crate. Its Linux `x11` and `wayland` features follow ruling R21.
- **`dirs` 7.0.0:** already in ui.

##### 4. How it meets the meters and rulings

- **CAP-031 and the boot assertions:** failures are caught at compile time (namespace, typed sidebar), by the `boots()` test in `cargo test`, and fail-fast at startup.
- **CAP-048 and R19:** two `bind` calls over two PostgreSQL instances, each with its own namespace.
- **CAP-049:** `object_store`, or degradation to reference-as-text.
- **CAP-039, CAP-041, CAP-020:** declared through `deep_link_scheme`, `sidebar` and `undo_window`.
- **CAP-003 and CAP-004:** the builder registers the scaffolded `ResourceDecl`s unchanged. Drift checking stays in the macros and `check`.
- **NFC-02:** the boot work before the window is an in-memory sweep plus one small file read, with no Backend wait.
- **NFC-31:** `build()` does no I/O, and the framework contacts only the configured Providers and Object Store.
- **NFC-32 and S1:** credentials go in as `Secret` values held inside Providers. Nothing the composer persists has a credential field, and every `Debug` path is redacted.
- **S2:** `LocalState` places Drafts under the data directory. Files are created lazily with 0700 directories and 0600 files on Unix.
- **NFC-05:** replicas are created lazily.
- **NFC-40 and NFC-41:** platform directories on Linux and macOS, and a single binary with no required runtime files.
- **NFC-30:** the composer contains no permission logic.

##### 5. Verification

1. `cargo test -p gpui-admin-ui app::`, headless over `MockProvider`:
   - two namespaces build successfully, and the `BootReport` lists both;
   - one fixture per `BootIssue` variant fails, and the error lists all issues in order (`insta` golden of the `Display` output);
   - a `Secret("hunter2")` never appears in `{:?}` of the built app.
2. Compile-fail fixtures using the macros' existing rustc UI harness:
   - a Resource from the billing namespace placed in a default scope;
   - a sidebar entry for a type that is not a Resource.
3. A starter compile test in the style of `scaffold_compiles`: a crate that depends only on the facade, the Provider and the scalar crates builds offline. The sample `main.rs` is also a `no_run` doc-test.
4. Live run of the showcase rewritten on `AdminApp`:
   - a harness spawns the binary and times until the `on_ready` line, cold, 10 times, maximum < 500 ms;
   - `strace -f -e trace=connect` shows only compose inet endpoints;
   - a relaunch restores the dock;
   - two PostgreSQL bindings load against compose.

##### 6. Risks and open sub-questions

- **Redundant `.provider("…")` string:** keep it, verified at boot, or remove it before 0.1.0. Settled by an operator ruling plus re-baselined scaffold goldens.
- **Literal crate paths in Snapshots:** the emitted Snapshots name `serde`, `uuid`, `time` and `rust_decimal` directly, so Adopters must `cargo add` them. Settled by the R13 walkthrough timing; the emitter could switch to facade paths instead.
- **Changing the macros' default core path:** settled by the workspace building and the macro UI tests passing after the internal users are updated.
- **Substrate cold start:** the cost of `gpui_component::init` and font loading against 500 ms is not measured. Settled by the probe in Verification step 4.
- **Rebuild time:** monomorphizing `(R, P)` per Resource adds to NFC-10's incremental rebuild. Settled by timing the SPK-GA-F006 200-Resource fixture.
- **Changes still pending at quit:** settled by the shell epic's interleaving test.

##### 7. Alternatives rejected

- **Trait-based app definition:** heterogeneous bindings would need one associated type per binding. Adding defaulted trait items later is "possibly-breaking" under Cargo's SemVer guide. It also departs from the ADR-002 builder idiom.
- **`admin_app!` macro:** ADR-002 keeps the macros crate for derivation only, with no IDE support for a DSL.
- **String-keyed provider lookup:** it would need a `dyn DataProvider`, which contradicts pinned ADR-003, or an `App<P>` that allows only one Provider type.
- **App generic over every Provider (heterogeneous list):** the type signatures and error messages are unfit for the 30-minute path.
- **TOML or other config file:** that is a hidden setting, and it risks credentials landing in files (NFC-32).
- **Records erased to JSON values:** this loses type-level identity and costs NFC-01 and NFC-05.
- **Builder in the facade crate:** guidelines define the facade as re-exports only, and R5 already lives in the ui crate.

##### 8. Sources

- Cargo SemVer compatibility guide (0.0.z rules, defaulted type parameters, defaulted trait items, glob hazard): https://doc.rust-lang.org/cargo/reference/semver.html, current edition, checked 2026-12-10.
- zeroize 1.9.2 (latest, Apache-2.0 OR MIT): https://crates.io/api/v1/crates/zeroize, checked 2026-12-10. MSRV 1.85 read from the local registry, `zeroize-1.9.2/Cargo.toml`.
- cargo-semver-checks 0.52.0, for the release pass under R5: https://crates.io/api/v1/crates/cargo-semver-checks, checked 2026-12-10.
- gpui-pre 0.3.16 local source, checked 2026-12-10: `Application::run`, `on_open_urls` and `on_reopen` in `app.rs` (lines 317 and 364); `set_app_identity` at line 2219; `on_app_quit` at line 3107; `WindowOptions.app_id` in `platform.rs` (line 2847); `Window::on_next_frame` in `window.rs` (line 3302). `gpui_platform::application()` from gpui-pre-platform 0.3.16. `gpui_component::init` from gpui-component 0.13.0.

### A5 — Adopter composition API: OpenAI Codex designer (gpt-6.2-astra)

##### 1. Decision

Make `gpui_admin::AdminApp` an owned Rust builder. Its constructor takes the application ID and one default Provider Binding. Each binding pairs a concrete Provider instance with a generated Snapshot namespace and accepts typed Resource declarations from that namespace. `build()` validates the complete application without opening a window or contacting a Backend. `run()` starts the validated application. This gives the Adopter one composition point while preserving ADR-002’s declaration values and ADR-003’s generic Provider calls.

##### 2. Design

Proposed onboarding `main.rs` for a one-table PostgreSQL schema. `connection` is Adopter code that obtains credentials and constructs a lazy PostgreSQL Provider. `admin::customers()` is scaffolded, and `schema` is generated from the committed Snapshot.

```rust
use gpui_admin::prelude::*;
use std::time::Duration;

mod admin;
mod connection;
mod schema;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let sales = Binding::new(schema::NAMESPACE, connection::postgres()?)
        .resource(admin::customers());

    AdminApp::new("org.example.sales", sales)
        .deep_link_scheme("sales-admin")
        .section(Section::new("Sales").resource::<schema::customer::Customer>())
        .undo_window(Duration::from_secs(5))
        .local_state(LocalState::per_user())
        .build()?
        .run()?;
    Ok(())
}
```

**Typed binding.** Add a generated namespace witness and an additive core trait `InSnapshot<N>: DerivedResource`. `Binding<N, P>::resource<R: InSnapshot<N>>(self, decl: ResourceDecl<R>) -> Self` captures the declaration and the shared instance of `P: DataProvider` together. The Snapshot banner supplies the binding key once. `AdminApp::new` accepts a default-namespace binding, and `.named_binding(binding)` accepts a named namespace. Thus `billing::Invoice` cannot compile in the sales binding even when both Providers have the same Rust type. Preserve `.provider("billing")` on existing declarations. Check literal disagreements during drift checking and compare `provider_or_default()`, derived metadata, and registration again at boot for computed declarations.

Inside each registration, retain the typed declaration for views, generate panel factories specialized to `(R, P)`, and take an erased summary for validation. Only heterogeneous factory invocation needs erasure. Reads, patches, IDs, and errors remain typed through the Replica and gateway. Keep the current globally unique `R::KEY` for links and panel kinds. Two Snapshots exposing `users` must produce a duplicate-key diagnostic naming both bindings. Supporting overlapping public keys would require a separate routing and persistence decision.

**Placement.** `gpui-admin` owns the builder, `Binding`, `Section`, `LocalState`, `BootReport`, and opaque `PreparedApp`. Its prelude exposes the composition types, canonical Resource builder vocabulary, and Snapshot and drift attributes. Qualified modules expose Provider and Object Store ports and supported UI extension types. Core owns identity, validation, mutation coordination, and gateway contracts. UI owns the GPUI event loop, dock factories, sidebar, and state stores. Macros emit namespace witnesses. Concrete PostgreSQL and S3 adapters remain independently selectable. CLI, conformance, transport internals, and dock implementation types stay outside the prelude.

**Configuration.** `.object_store<S: ObjectStore>(store: S)` accepts a concrete store through a private adapter for its asynchronous methods. Omission renders File/Image references as text. Upload starts after Undo expires and before record dispatch, with best-effort cleanup after rejection. Effective Undo duration is Resource override, then application default, then core’s five seconds. Today Scaffold emits an explicit five-second override. Add an explicit inheritance spelling to scaffolded declarations so changing the application default works for new projects. Existing numeric overrides retain their meaning. Sidebar sections preserve declaration order, with ungrouped Resources still reachable. The declared scheme opens content in a fresh Workspace through in-app entry or paste at P0.

**Startup and failure.** `build(self) -> Result<PreparedApp, BootReport>` runs both `resource::RegistrationSet::validate` and `registry::assert::check_boot_registrations`, including generated panel claims. It also checks binding names, scheme syntax, state configuration, and sidebar references. Return deterministic structured diagnostics identifying declaration owners and offending keys together. `PreparedApp::run(self) -> Result<(), LaunchError>` owns the main-thread event loop. A failed window-open task records its error, quits, and returns it to `main`.

Restore the active Workspace and geometry from local metadata, then enable visible panels to demand windows of records. A missing layout uses the starter layout. Malformed layouts and unknown panel kinds retain visible placeholders and warnings. Disk work runs off the UI thread. Provider I/O uses adapter-owned workers, preserving the existing dedicated HTTP runtime. An unreachable Backend degrades its own panels under R11.

##### 3. Dependencies

No new third-party crate is required for composition. The facade already depends on `gpui-admin-core`, `gpui-admin-ui`, and `gpui-admin-macros`, each workspace version **0.0.1**, MIT, MSRV **1.100.0**. Namespace witnesses, owned builders, and captured factories need only these members and `std`. The adapter decisions own their respective drivers.

##### 4. Binding meters and rulings

CAP-003/004/031/048 and R19 require generated declarations, binding-specific drift checks, and validation before launch. CAP-020/039/041/049 map directly to the builder methods. Under S1 and NFC-31/32, adapters take credential values from Adopter code, retain them only in memory, and redact diagnostics including error chains and `Debug`. Framework egress is confined to configured Backends and Object Store. Under S2, `LocalState` selects per-user config/data locations, with explicit per-user subdirectory overrides. Draft files use owner-only permissions, exclude credential-bearing fields, store eligible input in plaintext, and are deleted on save or discard. Layouts store neither Draft values nor credentials.

Lazy window demand preserves the NFC-01/05 scrolling and RSS budgets. Local-only restore removes Backend latency from NFC-02. Committed Snapshots support NFC-10/11. P1 can add optional `.session(...)`, `.permissions(...)`, and typed Resource action methods for CAP-053/054/057. Permission hints remain advisory under NFC-30. Backend and Object Store credentials remain subject to S1 independently of session-token storage.

##### 5. Verification

- Compile an external starter against actual CLI output without handwritten Resource implementations. Wrong-namespace registration must fail compilation. A stale declaration must fail the offline build at its source line. Duplicate keys and missing relation targets must return a complete boot report before window creation or egress.
- On Linux compose, browse and edit distinct sentinel rows through default and billing PostgreSQL bindings. Disconnect billing and verify sales remains usable. Exercise configured MinIO and absent-store text fallback. Inspect traffic, logs, error output, Draft permissions, and saved files using sentinel credentials.
- On Linux and macOS, relaunch the distributable alone with a saved split and an unavailable Backend. Verify interactive restored panels, including keyboard input. On reference hardware measure maximum process-start-to-interactive restore **<500 ms**, sustained **60 fps** at 10M records, **≤1 GB RSS**, and one-Resource incremental rebuild to running **<30 s**. Run the air-gapped build with dependencies provisioned. R13 requires a fresh agent following `docs/` verbatim to a working PostgreSQL admin in **<30 minutes**. These are proposed acceptance checks.

##### 6. Risks and open questions

The current scaffold imports `crate::schema` and `gpui_admin_core`, the CLI check assumes one Snapshot path, and Snapshot attributes require inline module bodies. The two-namespace external starter must prove generation, derivation, and build-time checking together before freezing the API. A restore probe with multiple saved panels must settle startup cost.

Treat the facade as compatibility-critical alongside the builder and Provider. Pre-1.0 breaks require a minor bump, migration note, and corresponding conformance or downstream fixture change. Keep builder fields private and new diagnostic categories non-exhaustive. Compile the prior starter on patch releases.

##### 7. Rejected alternatives

- A string-to-`dyn DataProvider` map cannot preserve the existing generic operations without replacing the Provider contract.
- An application-definition trait makes optional features obligations for implementors. A composition macro duplicates ordinary Rust sequencing and obscures declaration diagnostics.
- Automatic discovery or an external manifest introduces another authority for routing and credentials.

##### 8. Sources

Repository evidence checked **2026-12-10**, revision **897f644**. [Resource registration](https://github.com/SkrOYC/gpui-admin/blob/897f644/crates/gpui-admin-core/src/resource/registration.rs), [scaffold emitter](https://github.com/SkrOYC/gpui-admin/blob/897f644/crates/gpui-admin-cli/src/scaffold/emit.rs), [compatibility policy](https://github.com/SkrOYC/gpui-admin/blob/897f644/README.md), [operator rulings and addendum](https://github.com/SkrOYC/gpui-admin/blob/897f644/.constitution/reports/2026-12-10-interview-tasks.md). External API checked against the locked source **2026-12-10**. [gpui-pre 0.3.16 application event loop](https://docs.rs/crate/gpui-pre/0.3.16/source/src/app.rs).
