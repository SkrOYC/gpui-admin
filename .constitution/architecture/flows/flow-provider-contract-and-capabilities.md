---
job: JOB-04
capabilities: [CAP-034, CAP-044, CAP-045, CAP-046, CAP-047, CAP-048, CAP-049, CAP-052, CAP-053, CAP-054, CAP-061]
boundaries: [BND-05, BND-06, BND-08, BND-10, BND-11, BND-12, BND-13]
view: sequence
certainty: assumed
assumption: "Not yet exercised through a real interface. Realign ruling 2026-12-09 (reports/2026-12-09-interview-realign.md, Theme C) makes this the whole JOB-04 story: the pluggable contract, conformance, per-resource bindings, and none-mode with the reserved session route. CAP-049 (legacy CAP-608) is cited in the object-store section. The upload ordering and its failure paths are the object-upload chapter of flow-mutation-lifecycle. flow-multi-backend-binding, flow-unauthenticated-and-session, flow-conformance-validation, and flow-object-upload-lifecycle are removed. Their sections remain here, except the upload sequence, which remains on flow-mutation-lifecycle."
---
# Flow: Provider Contract & Capability Negotiation

**Job:** JOB-04. The Adopter builds, audits, and runs the admin under their own control.

**This file is the whole job.** `flow-multi-backend-binding`, `flow-unauthenticated-and-session`, and `flow-conformance-validation` are removed. Their capabilities, boundaries, and failure paths stay as named sections below. `flow-object-upload-lifecycle` is removed. Its ordering (PB-2, object-first inside the staged lifecycle) and its failure paths are the object-upload chapter of `flow-mutation-lifecycle`. This file cites CAP-049 and points at that chapter.

The consumer is the Adopter who has to trust the binary, and the Contributor who proves a Provider with no private privilege. At startup the gateway publishes the Capabilities the configured Provider declares. Pagination physics and freshness strategy are discovered from that declaration. Absence of a Capability reduces richness and leaves correctness intact. A candidate implementation meets the same suite the first-party Provider meets. Each Resource carries a Provider Binding, so one admin can span sovereign Backends, and a relation that crosses bindings is marked structurally verified only. None-mode is the P0 default: a private-network deployment has no sign-in surface, and the session-interruption route exists so a later auth mode extends it. The object store is a separate egress. The Adopter configures it or leaves it unconfigured. The Operator-facing upload order is a beat of mutation dispatch, told on the JOB-05 flow.

CAP-044 and CAP-047 also serve JOB-01. This flow tells the sovereignty story. The stand-up clock is `flow-adopter-onboarding`.

## Chapter: Capability negotiation

**Capabilities:** CAP-044 (legacy CAP-601, the sole pluggable communication path, elementary baseline), CAP-045 (legacy CAP-602, opt-in Capabilities; absence degrades richness and leaves correctness intact), CAP-047 (legacy CAP-604, a verified Provider against a real Backend ships in v1).

**Boundaries:** BND-06 (R1 Provider Gateway), BND-08 (R2 Resource Replica), BND-12 (R6 View & Form Engine).

**Kept from:** this file's negotiation sequence.

The client shapes its own behavior from what the Provider declares. Pagination physics and freshness strategy are discovered, not configured.

```mermaid
sequenceDiagram
    participant BOOT as Startup
    participant R1 as R1 Provider Gateway
    participant R2 as R2 Resource Replica
    participant R6 as R6 View & Form Engine
    participant BE as Backend

    BOOT->>R1: install configured Provider
    R1-->>BOOT: declared Capabilities<br/>{random-access paging? change feed? conditional update? counting?}

    rect rgb(240, 245, 240)
        Note over R2,R6: pagination physics (per Capability)
        alt random-access paging
            R6->>R2: any visible range demandable → true windowing,<br/>proportional scrolling with totals
        else sequential-only
            R6->>R2: frontier loading; no random jumps;<br/>totals treated as absent-able (CAP-606 posture at P1;<br/>baseline correctness at P0)
        end
    end

    rect rgb(240, 240, 245)
        Note over R1,R2: freshness strategy (per Capability)
        alt change feed declared
            BE-->>R1: event stream keeps warm Replicas fresh
        else no feed
            R2->>R2: staleness-driven refetch on observed queries<br/>(serve stale, refresh in background)
        end
    end

    Note over R1: every failure normalized into the shared error<br/>taxonomy before leaving the Gateway — no raw<br/>transport error crosses this boundary (CAP-601)

    Note over BE: CAP-604 posture: the first-party Provider is a<br/>consumer of the same public contract, verified by the<br/>Conformance Suite — zero private privileges
```

### Failure path — capability negotiation

Every failure is normalized into the shared error taxonomy before it leaves the gateway. A raw transport error does not cross BND-06 (CAP-044). A missing Capability selects the baseline path: sequential paging loads a frontier and treats totals as absent-able (the CAP-606 posture is P1; baseline correctness is P0), and a missing change feed refetches observed queries by staleness, serving stale rows while the refresh runs. The first-party Provider is a consumer of the public contract and holds no private privilege (CAP-047).

## Chapter: Conformance validation

**Capabilities:** CAP-046 (legacy CAP-603, the public Conformance Suite validates any Provider), CAP-047 (legacy CAP-604, the first-party Provider is verified by that same suite), CAP-061 (legacy CAP-1003, P1 — Contributors prove third-party Providers).

**Boundaries:** BND-05 (C1 Provider Contract & Conformance Suite).

**Absorbed from:** `flow-conformance-validation`.

The suite is the contract's executable meaning. Rule RSK-07 binds: a contract change without a suite change is an invalid change.

```mermaid
sequenceDiagram
    actor C as Contributor / Maintainer
    participant P as Candidate Provider implementation
    participant C1 as C1 Conformance Suite
    participant BE as Real or scripted Backend

    C->>C1: run suite against P
    loop contract obligations
        C1->>P: elementary reads, windowed lists,<br/>sparse mutations with previous-state
        P->>BE: translate & execute
        BE-->>P: responses
        P-->>C1: typed results / normalized errors
        C1->>C1: verify semantics (ordering honesty, error taxonomy<br/>fidelity, window correctness, idempotent reads)
    end
    loop declared Capabilities only
        C1->>P: capability obligations (feed delivery + reconnect,<br/>cursor sequencing, conditional-update conflicts, counting)
        C1->>C1: verify OR confirm capability is honestly undeclared
    end
    alt all obligations met
        C1-->>C: conformant (declared Capability set certified)
    else violations
        C1-->>C: precise failure list — which obligation,<br/>which semantics, observed vs required
    end
```

### Failure path — conformance

A violation produces a precise list: which obligation, which semantics, observed against required. Capability obligations run only for declared Capabilities, or the suite confirms the Capability is honestly undeclared. A contract change that does not change the suite is an invalid change (RSK-07).

## Chapter: Multi-backend binding and cross-provider relations

**Capabilities:** CAP-048 (legacy CAP-607, a Provider Binding per Resource), CAP-034 (legacy CAP-405, cross-provider Relations, structurally verified only). CAP-048 also serves JOB-01. This chapter extends the contract story.

**Boundaries:** BND-10 (R4 Registry), BND-12, BND-08, BND-06 (one gateway instance per binding).

**Absorbed from:** `flow-multi-backend-binding`.

Each Resource carries a build-time Provider Binding. A default binding covers single-Backend apps. Each Provider owns a namespaced Schema Snapshot. The registry resolves handlers per binding and keeps Replicas warm per Resource regardless of which Backend serves them.

```mermaid
sequenceDiagram
    participant APP as Adopter application (build time)
    participant R4 as R4 Registry
    participant R6 as R6 View & Form Engine
    participant R2A as R2 Replica (users)
    participant R2B as R2 Replica (invoices)
    participant GA as Gateway (Provider A)
    participant GB as Gateway (Provider B)
    participant BEA as Backend A
    participant BEB as Backend B

    Note over APP: build: declarations verified against their OWN<br/>binding's Snapshot; cross-binding Relation declared<br/>by hand → structural check only (target registered,<br/>types compatible) → visible UNVERIFIED marker (CAP-405)

    APP->>R4: register Resources with bindings
    R4->>R4: boot assertions: relation targets registered across<br/>bindings; missing target = launch failure (CAP-402)

    Note over R6,BEB: run time — same one-way truth chain per binding:<br/>View demands from the target's Replica; the Replica<br/>fetches through its own Gateway. No second data path.
    R6->>R2A: observe query (users bound to A)
    R2A->>GA: fetch window
    GA->>BEA: read
    BEA-->>GA: rows
    GA-->>R2A: install → notify → render
    R6->>R2B: embedded has-many list for invoices (bound to B)<br/>= an ordinary query entry in B's Replica (CAP-403)
    R2B->>GB: fetch window
    GB->>BEB: read
    BEB-->>GB: rows
    GB-->>R2B: install → notify → related List renders
    Note over R6: embedded foreign-binding lists reuse the SAME<br/>windowed/freshness machinery; their latency and failures<br/>are contained to that panel (degraded UX rules apply)
```

### Failure path — multi-backend binding

One unreachable Backend degrades only that binding's panels. Connectivity state is per gateway. A cross-provider relation renders contained errors when its foreign side fails, and the domestic side stays usable. Snapshot-backed checks exist only within a binding. Anything that crosses bindings says so in the build output, with a visible unverified marker (CAP-034). A missing relation target is a launch failure (CAP-031, also on the relations chapter of `flow-windowed-browsing`).

## Chapter: None-mode operation and session interruption

**Capabilities:** CAP-052 (legacy CAP-701, P0 — fully featured with no authentication). The chapter also reserves the P1 routes so their later addition is extension: CAP-053 (legacy CAP-702, pluggable auth) and CAP-054 (legacy CAP-703, advisory permission affordances). The session-interruption beat also serves JOB-05 and stays inside this chapter.

**Boundaries:** BND-13 (R7 Session & Access), BND-11, BND-12, BND-06.

**Absorbed from:** `flow-unauthenticated-and-session`.

```mermaid
sequenceDiagram
    participant BOOT as Startup
    participant R7 as R7 Session & Access
    participant R5 as R5 Workspace Shell
    participant R6 as R6 View & Form Engine
    participant R1 as R1 Provider Gateway

    BOOT->>R7: auth mode from Adopter's owned composition
    alt none-mode (P0 default)
        R7-->>R5: no sign-in surface; identity absent
        Note over R6: every capability fully functional —<br/>private-network deployments are first-class (CAP-701)
    else pluggable auth configured (P1, CAP-702)
        R7-->>R5: sign-in surface before Workspace
    end

    rect rgb(245, 242, 238)
        Note over R1,R5: reserved interruption route (exists at P0,<br/>exercised at P1)
        R1-->>R7: normalized "unauthenticated" from any call
        R7->>R5: raise session interruption
        Note over R5: Workspace persists; dirty form input preserved;<br/>Views contain zero auth logic — re-auth resumes in place
    end

    rect rgb(238, 242, 245)
        Note over R1,R6: advisory affordances (P1, CAP-703)
        R7-->>R6: permission hints (hide/disable) — advisory only
        R1-->>R7: normalized "forbidden" corrects a stale hint
        Note over R6: enforcement lives in the Backend, always
    end
```

### Failure path — session

None-mode presents no sign-in surface, and every capability stays functional (CAP-052). A normalized unauthenticated result from any gateway call raises a session interruption on the shell. The Workspace persists. Dirty form input is preserved. Views contain no auth logic, and re-authentication resumes in place. Permission hints are advisory. A normalized forbidden result corrects a stale hint. Enforcement stays in the Backend.

## Object store port (CAP-049)

**Capabilities:** CAP-049 (legacy CAP-608). Jobs: JOB-01 and JOB-04. File and image fields store binary objects through a configurable Object Store addressed by its own contract, with a first-party implementation against the dominant de-facto object-storage standard. An application without a configured Object Store degrades those fields to reference-as-text inputs.

**Boundaries the port uses:** BND-07 (R10 Object Store Port) is the only path to binary-object storage, and BND-14 (R8 Diagnostics & Logging) receives the orphan report. Those boundaries are crossed by the upload chapter of `flow-mutation-lifecycle`, which is why they are listed on that flow. This section cites the capability. The dispatch sequence is that chapter.

**Absorbed citation from:** `flow-object-upload-lifecycle`. The ordering (PB-2: dispatch-time, object-first inside the staged lifecycle, best-effort cleanup) and every failure path of that file live in `flow-mutation-lifecycle`, chapter "Object upload ordering", the companion sequence of that lifecycle.

The invariant the Adopter relies on: a committed Record never carries a dangling reference. Bytes land before the record write. Upload begins at dispatch, after the Undo Window, so a revoke uploads nothing. A definite Record rejection triggers best-effort cleanup. A cleanup that itself fails is reported to diagnostics as an orphaned object. An unknown Record outcome, such as a lost acknowledgement, keeps the object and reports it as a possible orphan, because the Backend may have committed the reference. The sequence and the failure paths are the object-upload chapter of `flow-mutation-lifecycle`. Unconfigured, the field is a reference-as-text input and that chapter does not run.

## Failure paths

A gateway error is a taxonomy value. A missing Capability selects the baseline pagination and freshness paths. A suite violation names the obligation, the required semantics, and the observation. A contract edit without a suite edit is invalid. One dead Backend degrades that binding's panels, and a cross-binding relation wears an unverified marker. None-mode has no sign-in. An unauthenticated result interrupts the session, preserves the Workspace and the dirty input, and leaves enforcement in the Backend. CAP-049's upload failures — nothing dispatched on upload failure, best-effort delete after a rejected record write, orphan report on a cleanup failure, and no committed Record pointing at nothing — are the failure path of the object-upload chapter on `flow-mutation-lifecycle`.
