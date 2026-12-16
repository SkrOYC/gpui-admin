# Provider contract

Normative signatures for the Provider module (`crates/gpui-admin-core/src/provider/mod.rs`). EPIC-B built it: `types.rs`, `query.rs`, `error.rs`, `traits.rs`, `capabilities.rs`, `auth.rs`, and `object_store.rs` under `crates/gpui-admin-core/src/provider/`, exercised by `gpui-admin-conformance`. The code is the authority for exact signatures; the Rust block below is the shape the code implements, kept for the doc comments it carries. This pin adds no operation.

## Pinned entities

Ruling: `reports/2026-12-09-interview-realign.md`, D-Q1. `pinned: true` because wave 3 runs the tracer core and the HTTP client against this shape after Epic B creates it. Those consumers may rely on the entities named here. `SyncProvider`, `FeedEvent`, `FeedSink`, and `FeedSubscription` stay in the planned block and are not pinned. A break of a pinned entity is a Provider-contract change under the existing compatibility policy (paired conformance change and a release note).

### Resource

`KEY`, `Record`, `Id`, `Field` (`FieldIdent`), `CreatePayload`. Implemented by derivation output. Never hand-written, except the tracer's hand-written stand-in that Epic F later replaces. Decided 2026-12-10 (X1): `Id` gains `serde::Serialize + serde::de::DeserializeOwned`, so Draft keys, Deep Links, the Shell's Edit-focus map, and Provider codecs share one id encoding; every `Id` in the tree (`u64`, `uuid::Uuid`, and composite tuples) already satisfies it.

### FieldIdent

`COUNT`, `index` (dense, `0..COUNT`), `name` (Snapshot-canonical field name).

### FieldSet

Set of fields over that field enum. Used for dirty sets, filter and sort sets, and invalidation diffs. It is a fixed-width `u128` mask, so a Resource declares at most 128 Fields; a compile-time assertion on `FieldIdent::COUNT` enforces the limit.

### UpdatePatch

Sparse update: dirty fields and their new values. Produced by form dirty-tracking (ADR-009).

### Query

Typed query. Fields: `filters` (`FilterClause`: `field`, `op`, `value`), `search` (`Option<String>`, distinct from filters), `sort` (field plus `SortDir`), `extension` (opaque per-Provider JSON). `FilterOp` is `Eq`, `Neq`, `In`, `Gt`, `Gte`, `Lt`, `Lte`, `Contains`, `IsNull`, `IsNotNull`. `SortDir` is `Asc` or `Desc`. `FilterValue` carries the typed scalars in the Rust block, including exact `Decimal` (never routed through `F64`). `FilterValue`'s exact `Decimal` is `rust_decimal::Decimal`, its `Uuid` is `uuid::Uuid`, and its `TimestampAware` instant is `time::OffsetDateTime`, at the `stack.yaml` pins. An unsupported operator is `DataError::UnsupportedQuery`. Null semantics follow SQL (OD-03): `Eq`, `Neq`, `In`, `Gt`, `Gte`, `Lt`, and `Lte` against a null operand or a null field value match no row; `IsNull` and `IsNotNull` are the only nullness tests. Sort order for nulls (decided 2026-12-10, X3): nulls sort largest, so they come last under `Asc` and first under `Desc`, which is the order a default PostgreSQL B-tree index serves.

### Window and cursor

`Window::Range { offset, len }` when pagination is `RandomAccess`. `Window::Cursor { after: Option<OpaqueCursor>, len }` when pagination is `SequentialCursor`. `OpaqueCursor` is opaque bytes.

### GetListParams and GetListResult

`GetListParams`: `query`, `window`. `GetListResult`: `items`, `total` (`Option`, absent when the Backend cannot count), `next` (`Option<OpaqueCursor>`, present only for `SequentialCursor`), and, decided 2026-12-10 (X3), `drifted`: rows the Provider fetched but could not decode, each with its window position, its id when decodable, the Field when known, and a message. A drifted row degrades that one row; it never fails the window (NFC-20). `drifted` is empty for every row the Provider could decode.

### DataError

`Unauthenticated`, `Forbidden`, `NotFound`, `UnsupportedQuery { reason }`, `Transport { retryable, source }`, `Provider(source)`. The only read-error currency across crate boundaries.

### MutationError

`Data` (a `DataError`), `Validation` (field, message), `Conflict` (conditional-update precondition failed).

### DataProvider

`capabilities`, `get_list`, `get_one`, `get_many`, `create`, `update` (`id`, `patch`, `previous`), `delete` (`id`, `previous`), `create_many`, `update_many`, `delete_many`. Async fn in the trait (ADR-003). Bulk methods return `BulkResult` (`ok` and `errors`, request order preserved, no overlap). A Provider without native bulk loops the singular methods. Wholesale `Err` means nothing was dispatched. Conditional update is singular-only: a bulk update or delete that would need per-record preconditions fails fast with `UnsupportedQuery` before any write, and does not use conflict-recovery. That fail-fast is allowed only when the Provider declares `conditional_update`; otherwise `update_many` and `delete_many` return a per-item `BulkResult` (OD-04). `update` sends `patch` for PATCH dialects and reconstructs `previous + patch` for PUT dialects. The conditional-update precondition comes from `previous`.

### Capabilities and PaginationMode

`Capabilities`: `pagination` (`PaginationMode`), `counting`, `search`, `conditional_update`, `change_feed`. `PaginationMode`: `RandomAccess` or `SequentialCursor`. Absence of a capability degrades richness only, never correctness.

### PermissionHints

Advisory only. Never authorization. Map of resource key to `ResourcePermissions`: `create`, `read`, `update`, `delete`, and `fields` (`FieldPermissionMask`, per-field read-allowed and write-allowed). Anything the Provider cannot map yields no hint.

### SyncProvider delivery

Not pinned. Delivery is at-least-once and unordered, and it is executor-driven: an event becomes observable once the subscriber's executor polls, and no Provider owes delivery without one. Dropping the `FeedSubscription` unsubscribes.

### Additive changes decided 2026-12-10 (X1, X3)

Ruling T2 in `reports/2026-12-10-interview-techspec.md`. Each is additive and ships with its paired conformance change and a release-note migration entry (Compatibility Policy section 3); none is in the code yet.

- **`Resource::Id: Serialize + DeserializeOwned` (X1).** Paired change: the derivation macros and `MockResource<R>` fixtures keep compiling under the new bound; no Conformance Obligation changes.
- **Null ordering (X3).** Paired change: a new sort obligation over a nullable Field requires nulls last under `Asc` and first under `Desc`, and `MockProvider`, which sorts nulls first today (`crates/gpui-admin-conformance/src/mock.rs`), changes to pass it.
- **`GetListResult::drifted` (X3).** Paired change: a new obligation requires a Provider fed one undecodable row in a window to return its siblings in `items` and that row in `drifted`, and the Replica installs it as a contained `DriftError` slot (`replica-entry.md`). Existing Providers satisfy it by returning an empty `drifted`.

### Conformance Suite

`gpui-admin-conformance` exercises this contract through public signatures only. `run(make)`, `run_with_feed(make)`, and `run_auth(&auth)` return a `Report` of `ObligationResult`s whose `Outcome` is `Passed`, `Failed { observed, required }`, or `Skipped`. Each Conformance Obligation has a stable id in `obligations::*` and drives the `fixture::Widgets` Resource. Capability declarations are checked for honesty, and the feed obligation waits a bounded number of cooperative yields. `MockProvider` binds any Resource through `MockResource<R>` function-pointer callbacks, without derive support, and passes the suite in both pagination modes.

### AuthProvider and NoAuth

`AuthProvider`: `check_session`, `login`, `logout`, `permission_hints`. `login` takes opaque `Credentials`. Success returns `Identity` (`display_name` optional). `NoAuth` ships in core: every method succeeds with an anonymous `Identity`.

```rust
//! NORMATIVE CONTRACT — Provider surface (R1 / C1).
//!
//! This file is the source-of-truth signature set for `gpui-admin-core::provider`.
//! Implementation may add inherent items but MUST NOT weaken, rename, or widen
//! these public signatures without the paired Conformance Suite change
//! (Compatibility Policy §3, RSK-07) .
//!
//! Vocabulary follows `.constitution/product/glossary.yaml` strictly.

use std::future::Future;
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Resource identity (emitted by derivation, ADR-001; authored via builders, ADR-002)
// ---------------------------------------------------------------------------

/// Implemented by derivation output for every Resource. Never hand-written.
pub trait Resource: 'static + Sized {
    /// Stable resource key used by the Routing airlock and Providers (e.g. "users").
    const KEY: &'static str;
    /// Record shape captured in the Schema Snapshot.
    type Record: Clone + Send + Sync + serde::de::DeserializeOwned + serde::Serialize + 'static;
    /// Record identity. Hash/Eq/Clone required by the record store.
    type Id: Clone + std::hash::Hash + Eq + Send + Sync + std::fmt::Debug + 'static;
    /// Typed field identity: the per-Resource generated field enum.
    type Field: FieldIdent;
    /// Payload for `create` — excludes server-owned Fields (Snapshot-classified).
    type CreatePayload: Send + Sync + serde::Serialize + 'static;
}

/// Generated per-Resource field enum contract: dense, indexable, bitset-friendly.
pub trait FieldIdent: Copy + Eq + std::hash::Hash + std::fmt::Debug + 'static {
    /// Total number of Fields in the Resource.
    const COUNT: usize;
    /// Dense index in `0..COUNT` (bitset position).
    fn index(self) -> usize;
    /// Snapshot-canonical field name (serialization key).
    fn name(self) -> &'static str;
}

/// Set of Fields over a Resource's field enum (dirty sets, filter/sort sets,
/// invalidation diffs). Backed by a fixed-width mask; intersection is one AND.
pub struct FieldSet<F: FieldIdent> { /* opaque */ _marker: std::marker::PhantomData<F> }

/// Sparse update: dirty Fields + their new values, serializable per Provider dialect.
/// Produced by form dirty-tracking (ADR-009).
pub struct UpdatePatch<R: Resource> { /* opaque */ _marker: std::marker::PhantomData<R> }

// ---------------------------------------------------------------------------
// Queries
// ---------------------------------------------------------------------------

/// Closed comparison operator set. Providers translate best-effort and MUST
/// reject unsupported operators loudly (`DataError::UnsupportedQuery`).
pub enum FilterOp { Eq, Neq, In, Gt, Gte, Lt, Lte, Contains, IsNull, IsNotNull }

/// One typed predicate over a Field.
pub struct FilterClause<R: Resource> {
    pub field: <R as Resource>::Field,
    pub op: FilterOp,
    pub value: FilterValue, // typed scalar/list; serialization dialect is Provider-owned
}

pub enum FilterValue {
    /* Bool, I32, I64, F64, Decimal(rust_decimal::Decimal, exact — never routed through F64),
       Text, Date, Time, TimestampNaive, TimestampAware(time::OffsetDateTime), Uuid(uuid::Uuid),
       List(Vec<FilterValue>), ... */
}
// Exact-decimal scalars exist because money corrupted through binary floats is
// a correctness failure (CAP-312); temporal kinds are distinct so rendering can
// be type-faithful (CAP-211): naive values render verbatim, aware instants
// convert only at display.

pub struct Query<R: Resource> {
    /// AND-composed typed predicates.
    pub filters: Vec<FilterClause<R>>,
    /// Free-text Search (distinct from Filters; CAP-203). Provider-supported only.
    pub search: Option<String>,
    pub sort: Vec<(R::Field, SortDir)>,
    /// Per-Provider extension escape hatch (opaque to core; keys documented by the Provider).
    pub extension: Option<serde_json::Value>,
}

pub enum SortDir { Asc, Desc }

/// Requested slice, shaped by the declared pagination Capability (ADR-006).
pub enum Window {
    /// RandomAccess capability: absolute row range.
    Range { offset: usize, len: usize },
    /// SequentialCursor capability: continue from an opaque cursor (None = start).
    Cursor { after: Option<OpaqueCursor>, len: usize },
}

pub struct OpaqueCursor(pub Box<[u8]>);

pub struct GetListParams<R: Resource> {
    pub query: Query<R>,
    pub window: Window,
}

pub struct GetListResult<R: Resource> {
    pub items: Vec<R::Record>,
    /// None on Backends that cannot count (SequentialCursor without Counting).
    pub total: Option<usize>,
    /// Present iff the Provider declared SequentialCursor.
    pub next: Option<OpaqueCursor>,
}

// ---------------------------------------------------------------------------
// Error taxonomy — the only error currency crossing crate boundaries
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum DataError {
    #[error("not authenticated")]              Unauthenticated,
    #[error("forbidden")]                      Forbidden,
    #[error("not found")]                      NotFound,
    #[error("query not supported: {reason}")]  UnsupportedQuery { reason: String },
    #[error("transport failure (retryable: {retryable})")]
    Transport { retryable: bool, #[source] source: Box<dyn std::error::Error + Send + Sync> },
    #[error("provider failure")]
    Provider(#[source] Box<dyn std::error::Error + Send + Sync>),
}

#[derive(Debug, thiserror::Error)]
pub enum MutationError<R: Resource> {
    #[error(transparent)]
    Data(#[from] DataError),
    /// Backend validation — routed onto the exact Fields (CAP-305).
    #[error("validation failed")]
    Validation(Vec<(R::Field, String)>),
    /// ConditionalUpdate capability precondition failed (ADR-009).
    #[error("conflict: record changed on the Backend")]
    Conflict,
}

/// Per-item bulk outcome (request order preserved).
pub struct BulkResult<R: Resource, T> {
    /// Succeeded items: (index into the request, payload/ack).
    pub ok: Vec<(usize, T)>,
    /// Failed items: (index into the request, error). Never overlaps `ok`.
    pub errors: Vec<(usize, MutationError<R>)>,
}

// ---------------------------------------------------------------------------
// The Provider contract (ADR-003: async fn in trait; used generically, never dyn)
// ---------------------------------------------------------------------------

/// Sole communication path to a Backend (CAP-601). Constructed with an injected
/// `Arc<dyn gpui_http_client::HttpClient>` where transport is HTTP; the contract
/// itself is transport-agnostic.
pub trait DataProvider: Send + Sync + 'static {
    /// Static declaration of Backend cooperation (CAP-602). Absence of a
    /// capability MUST degrade richness only, never correctness.
    fn capabilities(&self) -> Capabilities;

    fn get_list<R: Resource>(
        &self, params: GetListParams<R>,
    ) -> impl Future<Output = Result<GetListResult<R>, DataError>> + Send;

    fn get_one<R: Resource>(
        &self, id: R::Id,
    ) -> impl Future<Output = Result<R::Record, DataError>> + Send;

    fn get_many<R: Resource>(
        &self, ids: &[R::Id],
    ) -> impl Future<Output = Result<Vec<R::Record>, DataError>> + Send;

    fn create<R: Resource>(
        &self, payload: &R::CreatePayload,
    ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send;

    /// Sparse patch + previous baseline (ADR-009). PATCH dialects send `patch`;
    /// PUT dialects reconstruct `previous + patch`; ConditionalUpdate derives
    /// its precondition from `previous`.
    fn update<R: Resource>(
        &self, id: R::Id, patch: &UpdatePatch<R>, previous: &R::Record,
    ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send;

    fn delete<R: Resource>(
        &self, id: R::Id, previous: &R::Record,
    ) -> impl Future<Output = Result<(), MutationError<R>>> + Send;

    // -- Bulk forms (2026-08-21 realign: contract-level bulk operations) ------
    // Baseline semantics: Providers WITHOUT native bulk support loop the
    // singular methods internally; per-item outcomes follow singular semantics.
    // Outcomes are PER-ITEM (`BulkResult`): wholesale Err means nothing was
    // dispatched (e.g., fail-fast validation or an up-front capability
    // rejection); per-item failures ride `BulkResult.errors`. Partial-failure
    // reporting obligations are pinned by the Conformance Suite (RSK-07).
    // ConditionalUpdate does NOT extend to bulk at v0.x: bulk callers hold no
    // per-id baselines, so a Provider whose Backend requires per-record
    // preconditions for update/delete MUST fail fast BEFORE touching any
    // record with `Err(MutationError::Data(DataError::UnsupportedQuery))`
    // naming the limitation — deterministic, distinguishable from genuine
    // conflicts, and triggering no conflict-recovery UX (CAP-307 remains
    // singular-only).

    fn create_many<R: Resource>(
        &self, payloads: &[R::CreatePayload],
    ) -> impl Future<Output = Result<BulkResult<R, R::Record>, MutationError<R>>> + Send;

    fn update_many<R: Resource>(
        &self, ids: &[R::Id], patch: &UpdatePatch<R>,
    ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send;

    fn delete_many<R: Resource>(
        &self, ids: &[R::Id],
    ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send;
}

#[derive(Clone, Copy, Debug)]
pub struct Capabilities {
    pub pagination: PaginationMode,     // ADR-006
    pub counting: bool,                 // total available?
    pub search: bool,                   // CAP-203
    pub conditional_update: bool,       // CAP-307 / ADR-009
    pub change_feed: bool,              // gates SyncProvider paths (CAP-605)
}

#[derive(Clone, Copy, Debug)]
pub enum PaginationMode { RandomAccess, SequentialCursor }

// ---------------------------------------------------------------------------
// Optional capability sub-traits
// ---------------------------------------------------------------------------

/// Implemented only when `capabilities().change_feed` (P1: CAP-605).
pub trait SyncProvider: DataProvider {
    /// Subscribe to a Resource's change feed. Delivery: at-least-once, unordered.
    /// Reconnect contract: any interruption ⇒ core marks all warm queries stale.
    fn subscribe<R: Resource>(
        &self, sink: FeedSink<R>,
    ) -> impl Future<Output = Result<FeedSubscription, DataError>> + Send;
}

pub enum FeedEvent<R: Resource> {
    Upserted(R::Record),
    Deleted(R::Id),
}
pub struct FeedSink<R: Resource> { /* opaque sender */ _marker: std::marker::PhantomData<R> }
pub struct FeedSubscription { /* opaque; Drop = unsubscribe */ }

// ---------------------------------------------------------------------------
// Authentication surface (R7; none-mode is P0 — CAP-701)
// ---------------------------------------------------------------------------

pub trait AuthProvider: Send + Sync + 'static {
    fn check_session(&self) -> impl Future<Output = Result<Identity, DataError>> + Send;
    fn login(&self, credentials: Credentials) -> impl Future<Output = Result<Identity, DataError>> + Send;
    fn logout(&self) -> impl Future<Output = Result<(), DataError>> + Send;
    /// Advisory permission hints (CAP-703). NEVER authorization.
    fn permission_hints(&self) -> impl Future<Output = Result<PermissionHints, DataError>> + Send;
}

/// Ships in core: every method succeeds with an anonymous Identity.
pub struct NoAuth;

pub struct Identity { pub display_name: Option<String>, /* opaque claims */ }
pub struct Credentials { /* provider-defined; opaque to core */ }
/// Structurally advisory: consumable only by affordance APIs, not by mutation paths.
/// Carries the minimal declarative vocabulary (CAP-703): per-Resource CRUD
/// booleans plus per-Field read/write masks. Providers with richer schemes map
/// onto this vocabulary; anything unmapped simply yields no hint (affordance
/// defaults to enabled-and-corrected-by-backend-denial).
pub struct PermissionHints { /* resource_key -> ResourcePermissions */ }
pub struct ResourcePermissions {
    pub create: bool,
    pub read: bool,
    pub update: bool,
    pub delete: bool,
    /// Per-Field read/write mask over the Resource's field enum.
    pub fields: FieldPermissionMask,
}
/// Bitset keyed by the generated field enum (same machinery as FieldSet):
/// read-allowed and write-allowed masks per Field. Advisory only.
pub struct FieldPermissionMask { /* opaque */ }
```
