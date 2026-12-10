# Replica query entry — pinned shape

Pinned contract for `crates/gpui-admin-core/src/replica/entry.rs`. This is an entity list under ADR-005, not a new decision (`reports/2026-12-09-interview-realign.md`, D-Q1). No raw artifact is copied here.

GA-C001 creates the file. Stage 4 renames that ticket to GA-M001. The sidecar names GA-C001 as `owner` because that ticket's scope is the brace string `crates/gpui-admin-core/src/replica/{mod.rs,entry.rs}`, and the creator check is a path prefix, which does not treat the brace as covering `entry.rs`. Wave 4 runs the tracer shell and Epic D against this surface. Epic D may extend the file. Epic D may not break the entities below. A break is a contract change under the existing compatibility policy.

The mutation coordinator (`mutation/mod.rs`) is not this pin. Generation counters, range-set internals, overlay, totals, cursor continuation, the memoized joined view, and per-frame coalescing are Epic D extensions. They must preserve the five entities.

## Query key

Identity of one entry inside a Resource Replica.

- **filter.** The typed filter set from the Provider `Query` (field, operator, value).
- **sort.** The typed sort list from the Provider `Query` (field, direction).

A different (filter, sort) pair is a different entry. Search is not part of this key.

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
