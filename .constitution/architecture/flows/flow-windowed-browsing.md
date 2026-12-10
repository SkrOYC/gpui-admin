---
job: JOB-03
capabilities: [CAP-006, CAP-007, CAP-008, CAP-009, CAP-010, CAP-012, CAP-013, CAP-014, CAP-021, CAP-030, CAP-031, CAP-032, CAP-033, CAP-035, CAP-036, CAP-037, CAP-038, CAP-039, CAP-040, CAP-041, CAP-064]
boundaries: [BND-06, BND-08, BND-10, BND-11, BND-12, BND-15]
view: sequence
certainty: assumed
assumption: "Not yet exercised through a real interface. Realign ruling 2026-12-09 (reports/2026-12-09-interview-realign.md, Theme C) makes this the whole JOB-03 story. Chapter files removed in this patch, with each capability, boundary, and failure path kept as a named section: flow-degraded-connectivity, flow-filter-sort-search, flow-relations, flow-master-detail-follow, flow-workspace-persistence, and flow-deep-link. CAP-021 (legacy CAP-304) stays in the degraded chapter and is also on flow-mutation-lifecycle. CAP-031 (legacy CAP-402) stays cited here; its jobs list is JOB-02. CAP-038 also serves JOB-05; edit protection is a beat of the master-detail chapter. Evolution 2026-12-10 (reports/2026-12-10-interview-tasks.md): CAP-041 (P0 sidebar) opens the windowed-list chapter, CAP-064 (Connectivity State) joins the degraded chapter, and CAP-035 drops floating (CAP-062, P2)."
---
# Flow: Windowed Browsing (List & Show)

**Job:** JOB-03. The Operator spends the day in the admin: multi-panel work, live master-detail, and fluid browsing of large collections.

**This file is the whole job.** Six chapter files are removed in this patch: `flow-filter-sort-search`, `flow-relations`, `flow-master-detail-follow`, `flow-workspace-persistence`, `flow-deep-link`, and `flow-degraded-connectivity`. Each capability, boundary, and failure path from those files is a named section below.

The consumer is the Operator, in one process, one OS window per Workspace, with Replicas shared and kept warm. The day is one mechanism repeated. Opening a List observes a query entry on a Resource Replica and demands only the visible window. Narrowing that List with a filter, a sort, or a search observes a different query entry in the same Replica. A related List is a query entry on the target Resource's Replica, filtered by the relation Field. A detail panel follows the list selection. An Edit panel is keyed by Resource and Record and does not observe selection, so a moving selection cannot discard unsaved edits. Panels are arranged, and the arrangement comes back through the same string-resolution airlock a Deep Link uses. When the Backend stops answering, warm rows stay browsable and a save fails fast. The mutation lifecycle itself is `flow-mutation-lifecycle`.

Meters that shape the story: frame-rate scrolling at the 10M-record envelope (NFC-01), cold start under 500 ms (NFC-02), per-record fault containment (NFC-20), preserved input on a failed write (NFC-21, the degraded beat), total workspace restoration (NFC-22), and reconnect that converges panels without a manual refresh (NFC-23). The product boundary for connectivity is graceful interruption with no durable offline queue.

## Chapter: Windowed list and show

**Capabilities:** CAP-041 (declaration-driven sidebar; the Operator opens a Resource List from its entry), CAP-006 (legacy CAP-201, fluid Lists at any collection size), CAP-009 (legacy CAP-204, Show View), CAP-010 (legacy CAP-205, per-Record fault containment). Supports NFC-01 and NFC-20.

**Boundaries:** BND-11 (R5 Workspace Shell), BND-10 (R4 Registry), BND-12 (R6 View & Form Engine), BND-08 (R2 Resource Replica), BND-06 (R1 Provider Gateway).

**Kept from:** this file's identity sequence.

A List renders only visible rows from a memoized query view. Scroll misses demand windows asynchronously. A malformed Record degrades exactly one row.

```mermaid
sequenceDiagram
    actor O as Operator
    participant R5 as R5 Workspace Shell
    participant R4 as R4 Registry
    participant R6 as R6 View & Form Engine
    participant R2 as R2 Resource Replica
    participant R1 as R1 Provider Gateway
    participant BE as Backend

    O->>R5: choose a Resource in the sidebar (CAP-041;<br/>entries and sections come from declarations)
    R5->>R5: open List panel for that Resource
    R5->>R4: resolve Resource handler
    R4->>R4: warm Replica if cold (owning handle held)
    R4-->>R5: concrete handler
    R5->>R6: mount List View
    R6->>R2: observe query (filter, sort); demand visible range

    alt range miss
        R2->>R1: fetch window [i..j] (async; generation-tagged)
        R6-->>O: placeholders for unloaded rows (UI never blocks)
        R1->>BE: windowed read
        BE-->>R1: rows + total (if counting Capability)
        R1-->>R2: typed results
        R2->>R2: install records; rebuild memoized view
        R2-->>R6: change notification (coalesced per frame)
        R6-->>O: rows render
    else range loaded
        R2-->>R6: read-time view, O(1)
    end

    O->>R6: scroll (visible range changes)
    R6->>R2: demand new range (in-flight ranges deduplicated)

    alt one Record malformed (Drift at run time)
        R2->>R2: store as contained per-Record fault
        R6-->>O: single bounded error row;<br/>all sibling rows fully usable (CAP-205)
    end

    O->>R6: open a Record
    R6->>R2: read Record (warm) / fetch one (miss)
    R6-->>O: Show View through declared Projection (CAP-204)
```

### Failure path — windowed list and show

A range that is not loaded renders placeholders. The UI does not block on the fetch. In-flight ranges are deduplicated, and a generation tag discards a stale response. One malformed Record is a contained per-Record fault: a single bounded error row, with every sibling row usable (CAP-010). A Show View reads the warm Record or fetches the one miss, through the declared Projection.

## Chapter: Typed filters, sort, and search

**Capabilities:** CAP-007 (legacy CAP-202, typed Filters and sort; an invalid Field is inexpressible; multi-column ordering is expressible), CAP-008 (legacy CAP-203, free-text Search where the Backend supports it, and a labeled client-side fallback where it does not), CAP-012 and CAP-014 (legacy CAP-207 and CAP-209, column show/hide masks and prev/next navigation). Masks and prev/next operate over these same query entries and do not change their identity.

**Boundaries:** BND-12, BND-08, BND-06.

**Absorbed from:** `flow-filter-sort-search`.

Filter and sort identity comes from build-time typed field identity. A nonexistent Field cannot be referenced. A changed (filter, sort) pair is a different query entry. Results are never client-simulated.

```mermaid
sequenceDiagram
    actor O as Operator
    participant R6 as R6 View & Form Engine
    participant R2 as R2 Resource Replica
    participant R1 as R1 Provider Gateway
    participant BE as Backend

    Note over R6: Filter/sort controls derive from typed<br/>field identity (B4). Invalid Field = build failure,<br/>not a runtime path.

    O->>R6: set Filter (typed predicate) / change sort
    R6->>R2: observe query under new (filter, sort) key
    R2->>R2: new query entry (prior entry stays warm,<br/>subject to staleness/eviction)
    R2->>R1: fetch first window for new key
    R1->>BE: translated read (closed operator set)
    alt operator unsupported by this Provider
        R1-->>R6: loud, typed rejection (never silent drop)
        R6-->>O: filter marked unsupported for this Backend
    else supported
        BE-->>R1: rows
        R1-->>R2: install; memoize view
        R2-->>R6: notification → rows render
    end

    O->>R6: type in Search box (free-text)
    alt Search supported (contract surface)
        R6->>R2: query with search term (part of query key)
        R2->>R1: fetch (debounced by R6)
        R1->>BE: search-capable read
        BE-->>R1: matches
        R1-->>R2: install → render
    else not supported
        R6-->>O: labeled client-side fallback: case-insensitive substring<br/>over LOADED window rows only, visibly badged "searching<br/>loaded rows" — honest partial coverage, never silent completeness
    end
```

### Failure path — filters, sort, and search

An invalid Field is a build failure, because the control is generated from typed field identity. An operator the Provider does not support is a loud typed rejection, and the filter is marked unsupported for this Backend. Search that the contract does not offer falls back to a case-insensitive substring over loaded window rows only, visibly badged "searching loaded rows". The badge states the partial coverage. The prior query entry stays warm, subject to staleness and eviction.

## Chapter: Relations

**Capabilities:** CAP-030 (legacy CAP-401, belongs-to inputs and has-many Lists), CAP-031 (legacy CAP-402, an unknown target cannot ship), CAP-032 (legacy CAP-403, related Lists behave as top-level Lists), CAP-033 (legacy CAP-404, many-to-many over detected Junctions). CAP-031's jobs list is JOB-02. The startup failure is a beat of this chapter, so the capability stays cited on this job's story.

**Boundaries:** BND-10, BND-12, BND-08, BND-06.

**Absorbed from:** `flow-relations`.

A related List is a query entry in the target Resource's Replica whose filter is the relation Field. Windowing, invalidation, and Pending Changes apply with no second mechanism. Many-to-many compiles to a Junction-filtered query on the target Replica. Where declared, pick-one gains multi-select. A non-pure junction falls back to ordinary has-many editing.

```mermaid
sequenceDiagram
    participant BOOT as Startup
    participant R4 as R4 Registry
    actor O as Operator
    participant R6 as R6 View & Form Engine<br/>(Show View, Resource A)
    participant R2B as R2 Replica of Resource B (target)
    participant R1 as R1 Provider Gateway
    participant BE as Backend

    Note over BOOT,R4: CAP-402 — completeness assertion
    BOOT->>R4: register all derived Resource handlers
    R4->>R4: assert every declared Relation target registered
    alt target missing
        R4-->>BOOT: startup failure with clear message<br/>(never a mid-session surprise)
    end

    O->>R6: open Record of A (has-many B)
    R6->>R4: resolve relation edge A→B (first use)
    R4->>R4: resolve once, cache concrete edge;<br/>warm B's Replica if cold (warm = visited OR referenced)
    R4-->>R6: concrete typed edge

    R6->>R2B: observe query {relation Field = this Record}
    Note over R2B: an ordinary query entry — windowing,<br/>memoized view, staleness, overlay all apply (CAP-403)
    R2B->>R1: fetch window
    R1->>BE: related read
    BE-->>R1: rows
    R1-->>R2B: install → notification → related List renders

    Note over R2B: reparenting is automatic: a B whose relation<br/>Field changes touches a filter Field of this query →<br/>field-aware invalidation refetches membership

    Note over R6: belongs-to input (CAP-401): pick-one control<br/>searches B through the same Replica/query path

    Note over R6,R2B: many-to-many (CAP-404): declared over the Junction J;<br/>renders as an embedded List of B filtered {junction FK = this A}<br/>— same query-entry machinery; pick-one gains multi-select,<br/>each selection staging a Pending Change on a J row through<br/>the standard mutation lifecycle
```

### Failure path — relations

A declared Relation whose target is not registered fails at startup with a clear message. It does not surface mid-session (CAP-031). The first use resolves the edge once and caches it, warming the target Replica when it is cold. Warm means visited or referenced. Reparenting refetches membership because the relation Field is a filter Field of the query. Each many-to-many selection stages a Pending Change on a Junction row through the mutation lifecycle in `flow-mutation-lifecycle`. A cross-binding relation's structural-only verification is the multi-backend chapter of `flow-provider-contract-and-capabilities`.

## Chapter: Master-detail follow and edit protection

**Capabilities:** CAP-037 (legacy CAP-503, detail Follows list selection live; closing the source freezes the follower), CAP-038 (legacy CAP-504, Edit never Follows selection; focus an existing Edit instead of duplicating it). CAP-038 also serves JOB-05. The data-loss protection is a beat of this chapter.

**Boundaries:** BND-11, BND-12, BND-08.

**Absorbed from:** `flow-master-detail-follow`.

Follow is panel-local selection observation. It is browse-only. The two data-loss hazards — a moving selection under an edit, and twin edit panels — are structurally impossible.

```mermaid
sequenceDiagram
    actor O as Operator
    participant LP as List Panel (R5/R6)
    participant DP as Detail Panel (Show, following)
    participant R5 as R5 Workspace Shell
    participant R2 as R2 Resource Replica

    O->>LP: open detail from a row
    R5->>DP: mount Show; observe LP's panel-local selection
    O->>LP: select another row
    LP-->>DP: selection change (observation)
    DP->>R2: read newly selected Record (warm or fetch)
    DP-->>O: detail tracks live (CAP-503)

    alt source List panel closes
        R5->>DP: observation dropped
        Note over DP: follower freezes on last value —<br/>now an ordinary independent panel
    end

    rect rgb(245, 240, 240)
        Note over O,R5: Edit protection (CAP-504)
        O->>LP: open EDIT from a row
        R5->>R5: Edit panels are keyed by (Resource, Record)
        alt already open for this Record
            R5-->>O: focus existing Edit panel — no duplicate,<br/>no divergent dirty twins
        else not open
            R5->>DP: mount independent Edit panel
            Note over DP: NEVER observes selection — a moving<br/>selection cannot discard unsaved edits,<br/>structurally rather than by prompt
        end
    end
```

### Failure path — master-detail

Closing the source List drops the observation. The follower freezes on the last value and becomes an ordinary independent panel. An Edit panel is keyed by (Resource, Record). A second open focuses the existing panel, so two dirty copies of one Record cannot diverge. The Edit panel does not observe selection, so a moving selection cannot discard unsaved edits. The protection is structural.

## Chapter: Workspace arrangement and restoration

**Capabilities:** CAP-035 (legacy CAP-501, split, tab, edge-dock, and maximize Panels; free floating is the P2 CAP-062), CAP-036 (legacy CAP-502, the layout persists locally and restores intact). Supports NFC-22. Implements the total-restoration rule (RSK-08).

**Boundaries:** BND-11, BND-15 (R9 Local State Store), BND-10, BND-12.

**Absorbed from:** `flow-workspace-persistence`.

One process, one OS window per Workspace, shared warm Replicas. Restoration rebuilds Panels through the same string-resolution airlock Deep Links use.

```mermaid
sequenceDiagram
    actor O as Operator
    participant R5 as R5 Workspace Shell
    participant R9 as R9 Local State Store
    participant R4 as R4 Registry
    participant R6 as R6 View & Form Engine

    O->>R5: split / tab / edge-dock / maximize Panels (CAP-035)
    R5->>R5: update panel tree
    R5->>R9: persist layout (debounced; local file I/O)
    Note over R9: layout only — never Backend data,<br/>never credentials, never shareable state

    Note over O,R5: ... application relaunch ...

    R5->>R9: load persisted Workspace layouts
    R9-->>R5: layout descriptions (panel kinds as strings + state)
    loop each described panel
        R5->>R4: resolve panel kind string (Routing airlock, entry 2)
        alt resolvable
            R4-->>R5: concrete handler
            R5->>R6: mount View (Replica warms lazily on first read)
        else unresolvable (Resource removed since persist)
            R5->>R5: mount inert placeholder panel naming<br/>what it referenced (RSK-08: restore is total,<br/>never crashes, never drops the arrangement)
        end
    end
    R5-->>O: Workspace intact (NFC-22)
```

### Failure path — workspace restoration

The persisted payload is the layout. It holds no Backend data, no credentials, and no shareable state. A panel kind that no longer resolves mounts an inert placeholder that names what it referenced. Restoration is total: the arrangement is kept, and the process does not crash (RSK-08, NFC-22). A resolvable panel mounts through the registry, and its Replica warms on the first read.

## Chapter: Deep link entry

**Capabilities:** CAP-039 (legacy CAP-505, a Deep Link is one primary Panel under the application's declared scheme, in a fresh Workspace, and the personal layout is not encoded), CAP-013 (legacy CAP-208, Saved Query sharing: a link may carry the typed Query), CAP-040 (legacy CAP-506, OS handoff, P1). At P0 the link is opened by in-app address entry or the share sheet. OS-level registration of the declared scheme is the P1 beat.

**Boundaries:** BND-11, BND-10, BND-12, BND-08, BND-15 (a received query may be bookmarked locally).

**Absorbed from:** `flow-deep-link`.

Session decision: a single process, one OS window per Workspace, and a link activates the running instance. Payload shape: a readable path plus query parameters under the Adopter-declared scheme (`<app-scheme>://<resource>/record/<id>` or `<app-scheme>://<resource>?filter=…&sort=…&search=…`). Typed queries serialize losslessly via snapshot-canonical field names. Links are reviewable and pasteable.

```mermaid
sequenceDiagram
    actor O2 as Operator (receiving a link)
    participant APP as Application (single instance)
    participant R5 as R5 Workspace Shell
    participant R4 as R4 Registry
    participant R6 as R6 View & Form Engine
    participant R2 as R2 Resource Replica

    O2->>APP: open Deep Link (in-app address entry / share-sheet at P0;<br/>OS handoff for the declared scheme at P1)
    alt instance already running
        APP->>APP: activate running instance (no second process)
    else cold start
        APP->>APP: launch (<500ms to interactive, NFC-02)
    end

    APP->>R5: open FRESH Workspace window for the link
    Note over R5: the link identifies content, never anyone's<br/>layout — receiver's existing Workspaces untouched
    R5->>R4: resolve resource string + optional typed Query<br/>(Routing airlock, entry 1)
    alt resolvable
        R4-->>R5: concrete handler (+ deserialized Query if present)
        R5->>R6: mount the one primary Panel (Show of a Record,<br/>or a List pre-loaded with the link's Saved Query)
        R5->>R5: offer local bookmark of a received query (R9)<br/>— sharing carries content; bookmarks are personal
        R6->>R2: read/fetch Record
        Note over R2: Replicas are process-shared — if another<br/>window already warmed this Resource,<br/>the data is instantly available
    else unknown resource string
        R5-->>O2: clear "not found" panel (link rot is honest,<br/>not a crash)
    end
```

### Failure path — deep link

An unknown resource string mounts a clear "not found" panel. Link rot is reported and does not crash the process. A running instance is activated; a second process is not started. A cold start is interactive inside the cold-start meter (NFC-02). The link identifies content. The receiver's existing Workspaces stay as they are. A bookmark of a received query is personal local state (BND-15). Sharing carries the typed Query, and the bookmark stores that query.

## Chapter: Degraded connectivity and recovery

**Capabilities:** CAP-064 (persistent Connectivity State indicator per Backend; loaded Records marked stale; Pending Changes stay honest), CAP-006 (legacy CAP-201, warm Lists stay browsable), and CAP-021 (legacy CAP-304, a failed save preserves input). Unhappy-path companion to those capabilities and to NFC-23. Implements the session-decided degraded mode and the reconnect rule from `resilience.md`. The product boundary is `out-of-scope/offline-first.md`: graceful interruption, and no durable offline queue. CAP-021's jobs list is JOB-05. The fail-fast beat stays inside this unhappy path, and the mutation flow tells the same preservation once a dispatch has been attempted.

**Boundaries:** BND-06, BND-08, BND-11, BND-12.

**Absorbed from:** `flow-degraded-connectivity`.

```mermaid
sequenceDiagram
    actor O as Operator
    participant R6 as R6 View & Form Engine
    participant R2 as R2 Resource Replica
    participant R1 as R1 Provider Gateway
    participant R5 as R5 Workspace Shell
    participant BE as Backend

    BE--xR1: requests failing
    R1->>R1: connectivity: healthy → degraded → unreachable
    R1-->>R5: state change
    R5-->>O: persistent status banner (honest, non-modal)

    Note over R2,R6: reads — warm data stays fully browsable<br/>with staleness indication; failed window regions<br/>render placeholder-with-retry, never an empty lie

    O->>R6: attempts a save while unreachable
    R6-->>O: attempt fails fast → preserved-input retry state<br/>(no durable queue; retry is an Operator act)

    BE-->>R1: connectivity restored
    R1->>R2: global staleness pass (same rule as change-feed<br/>reconnect: assume everything was missed)
    R2->>R1: refetch observed queries (serve stale, refresh)
    R1-->>R5: healthy
    R5-->>O: banner clears; Panels converge to Backend truth<br/>without manual refresh (NFC-23)
```

### Failure path — degraded connectivity

The gateway moves connectivity from healthy to degraded to unreachable and tells the shell. The shell shows a persistent, honest, non-modal Connectivity State indicator for that Backend (CAP-064); with several Provider Bindings, only the Panels bound to the affected Backend are marked. Warm data stays fully browsable with a staleness indication. A failed window region renders a placeholder with retry. A save attempted while unreachable fails fast into a preserved-input retry state. Retry is an Operator act. There is no durable offline queue. On restore, a global staleness pass assumes every change was missed, the same rule as a change-feed reconnect. Observed queries refetch, stale rows are served while the refresh runs, the banner clears, and panels converge to Backend truth without a manual refresh (NFC-23).

## Failure paths

Browsing fails in place and stays honest. An unloaded row is a placeholder. A malformed Record is one bounded error row. An unsupported filter is a typed rejection. Search without a contract surface is a badged scan of loaded rows. A missing relation target fails at startup. An Edit panel does not follow selection, and a second Edit focuses the first. An unresolvable restored panel is a named inert placeholder, and the rest of the arrangement remains. An unknown Deep Link is a not-found panel. An unreachable Backend leaves warm rows usable, fails a save fast with the input preserved, and on reconnect refetches every observed query under the missed-everything rule.
