# Replica query entry — pinned shape

Pinned contract for `crates/gpui-admin-core/src/replica/entry.rs`. This is an entity list under ADR-005, not a new decision (`reports/2026-12-09-interview-realign.md`, D-Q1). No raw artifact is copied here.

GA-M001 created the file and Epic D extended it; `replica::minimal` and `replica::entry` tests exercise the entities below. Epic D kept them intact: `RecordStore` lives in `replica::store` (re-exported from `replica::entry`), each installed row is a `RecordSlot<R>` (`Result<Arc<R::Record>, DriftError>`) written into the store before observers run, in-flight range spans and cursor tokens are tracked separately, and optimistic overlays sit in a separate per-id map read over the canonical slots so rollback is subtraction (ADR-005). A later break of these entities is a contract change under the existing compatibility policy.

Tech-spec v0.3.2 corrected the query key before the file existed, so that correction owed no migration note.

The mutation coordinator (`mutation/mod.rs`) is not this pin. Generation counters, range-set internals, overlay, totals, cursor continuation, the memoized joined view, and per-frame coalescing are Epic D extensions that preserve the five entities.

## Query key

Identity of one entry inside a Resource Replica. The key is (filter, sort, search).

- **filter.** The typed filter set from the Provider `Query` (field, operator, value).
- **sort.** The typed sort list from the Provider `Query` (field, direction).
- **search.** The Provider `Query.search` field, `Option<String>`, distinct from filters.

A different (filter, sort, search) triple is a different entry. `None` and `Some(term)` differ. Two terms with the same filter and sort are two entries.

D-Q1 listed this key as (filter, sort). Omitting `search` was an oversight, not a decision (`reports/2026-12-09-interview-realign.md`, Addendum). `flow-windowed-browsing`, chapter "Typed filters, sort, and search", already puts a supported search term in the query key.

When `Capabilities.search` is false, the shell's labeled substring over loaded rows stays on the entry whose `search` is `None`. That scan does not allocate a second entry. It is the unsupported branch of the same chapter.

## Window demand

The shell asks the entry for a visible slice.

- **window.** A Provider `Window`: `Range { offset, len }` or `Cursor { after, len }`.
- The entry fetches only the part of that window it does not already hold.
- A demand for a range that is already in flight does not issue a second fetch.

## Record install

A successful fetch installs the returned records into the replica record store before any observer hears about them. Installs are the immutable record values ADR-005 describes (pointer swap of an `Arc`). The entry does not show a demanded row as loaded before that install.

## Observer notification

An observer registered on the entry is notified once a demanded window's records have installed.

Epic D may coalesce several installs into one notification per frame. It may not drop the notification of an install, and it may not notify before the install.

## Contained per-record drift

A record that cannot be installed is a per-record fault (`Result` with `DriftError` in the ADR-005 store), not a failed entry.

- Sibling records stay installed and usable.
- The fault stays on that record so the shell can render one contained error row.
