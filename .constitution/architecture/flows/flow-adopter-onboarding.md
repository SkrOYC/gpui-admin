---
job: JOB-01
capabilities: [CAP-001, CAP-002, CAP-003, CAP-059, CAP-060]
boundaries: [BND-01, BND-02, BND-03, BND-04, BND-05, BND-06, BND-07, BND-08, BND-09, BND-10, BND-11, BND-12, BND-13, BND-14, BND-15]
view: sequence
certainty: assumed
assumption: "Not yet exercised through a real interface. Realign ruling 2026-12-09 (reports/2026-12-09-interview-realign.md, Theme C) makes this the whole JOB-01 story: schema capture and scaffold are the first chapter of the stand-up journey, beside the public showcase (CAP-059, legacy CAP-1001) and the 30-minute path (CAP-060, legacy CAP-1002). The schema-capture chapter file is removed in this patch; its capabilities, boundaries, and failure path are the first chapter. The boundary list includes every runtime container because the showcase composes them; the journey sequence labels that composition R1–R9."
---
# Flow: Adopter Onboarding & Showcase

**Job:** JOB-01. The Adopter stands an admin up from a schema that already exists.

**This file is the whole job.** Capture and scaffold were `flow-schema-capture-and-scaffold`. That file is removed in this patch. Nothing in it is dropped here.

The consumer is the Adopter on a fresh machine, on a clock. The one online act is introspection. Scaffold writes declarations the Adopter owns and the scaffolder never overwrites. The build is offline. A clean build yields a binary that reads the Adopter's own Backend through the gateway. The public showcase is that same journey, already walked, against a conformance-verified Provider. The 30-minute budget (CAP-060, legacy CAP-1002) is why each step is a short container interaction rather than a debugging maze: a declaration inconsistency names the exact line.

Meters that shape the story: the build is air-gapped after capture (NFC-11), and a failure names an exact location (NFC-12).

## Chapter: Schema capture and scaffold

**Capabilities:** CAP-001 (legacy CAP-101, offline Snapshot capture), CAP-002 (legacy CAP-102, two Schema Source classes, one semantics), CAP-003 (legacy CAP-103, one-time owned Scaffold). CAP-001 also serves JOB-02; the refusal story is `flow-drift-detection-at-build`.

**Boundaries:** BND-01 (B1 Introspection Frontends), BND-02 (B2 Snapshot Store), BND-03 (B3 Scaffolder).

**Absorbed from:** `flow-schema-capture-and-scaffold`.

The Adopter's first contact: external truth becomes owned declarations. Both frontends converge on identical Snapshot semantics. Scaffolding is a one-time act. The code it writes belongs to the Adopter after that.

```mermaid
sequenceDiagram
    actor A as Adopter
    participant B1 as B1 Introspection Frontend<br/>(catalog OR api-description)
    participant SS as Schema Source (external)
    participant B2 as B2 Snapshot Store
    participant B3 as B3 Scaffolder

    A->>B1: capture (explicit invocation)
    B1->>SS: introspect structure (only network moment)
    SS-->>B1: types, nullability, defaults,<br/>server-owned fields, relations
    B1->>B1: normalize to neutral Snapshot semantics
    B1->>B2: write Snapshot (file handoff, overwrite-always)
    Note over B2: Reviewable diff in version control.<br/>Machine-owned; hand-edits prohibited.

    A->>B3: scaffold Resource (one-time)
    B3->>B2: read Snapshot (hermetic, no network)
    B3->>B3: infer labels, input kinds, requiredness,<br/>Relations, Projections
    B3-->>A: explicit, editable Resource declarations
    Note over A: Adopter reviews, edits, owns.<br/>Scaffolder never regenerates over these.

    alt weak Schema Source truth (api-description lacking nullability/relations)
        B3-->>A: conservative defaults materialized VISIBLY<br/>with markers for Adopter review
    end
```

### Failure path — schema capture and scaffold

Weak Schema Source truth materializes as conservative defaults with visible markers, and the Adopter reviews them. The Snapshot is machine-owned: hand-edits are prohibited, and regeneration overwrites. The network exists only at the explicit capture. Scaffold and every later build read the Snapshot by file handoff.

## Chapter: Thirty-minute path and public showcase

**Capabilities:** CAP-059 (legacy CAP-1001, public showcase of every P0 capability against the verified Backend), CAP-060 (legacy CAP-1002, fresh install to a working admin over the Adopter's own Schema Source in under 30 minutes).

**Boundaries:** BND-01, BND-02, and BND-03 as the toolchain; BND-04 (B4 Derivation & Verification) for the offline build; BND-05 through BND-15 because the showcase is a composition of the contract and every runtime container. The sequence below labels that composition R1–R9; the object-store port (BND-07) and diagnostics (BND-14) are part of the same composition and are cited with CAP-049 on `flow-provider-contract-and-capabilities`.

**Kept from:** this file's stand-up journey. The capture detail lives in the chapter above; this chapter is where that detail sits on the clock.

```mermaid
sequenceDiagram
    actor A as Adopter (fresh machine)
    participant TC as Toolchain (B1/B2/B3)
    participant B4 as B4 Derivation & Verification
    participant APP as Their Admin Application (R1–R9)
    participant SS as Their Schema Source
    participant BE as Their Backend

    Note over A: minute 0 — install toolchain,<br/>create project from starter
    A->>TC: capture own Schema Source
    TC->>SS: introspect (the one online act)
    TC-->>A: committed Snapshot (reviewable)

    A->>TC: scaffold chosen Resources
    TC-->>A: owned declarations — readable defaults,<br/>edit or accept (minute ~10)

    A->>B4: build (offline)
    alt clean
        B4-->>A: application binary
    else any declaration inconsistency
        B4-->>A: failure naming the exact line —<br/>the 30-minute path has no debugging maze in it
    end

    A->>APP: run against own Backend (configured Provider)
    APP->>BE: first reads through the Gateway
    APP-->>A: working admin — windowed Lists, forms,<br/>Workspace — inside the 30-minute budget (CAP-1002)

    Note over A,BE: CAP-1001 — the public showcase is this same<br/>journey, pre-walked: composition of every runtime<br/>container + the conformance-verified Provider against<br/>a real, publicly reachable Backend, demonstrating<br/>every P0 capability live
```

### Failure path — thirty-minute path

Any declaration inconsistency fails the build with a message that names the exact line. The 30-minute path has no debugging maze in it. The showcase is the same journey pre-walked, so a showcase that cannot demonstrate a P0 capability is a failed walk of this story, not a separate product.

## Failure paths

Capture against a weak Schema Source yields visible conservative markers, and the Adopter reviews them before the declarations are trusted. After capture, the build is offline. A declaration that contradicts the Snapshot fails at BND-04 with the exact location, which is the same refusal JOB-02 tells in full. The running admin's first read goes through the gateway to the Adopter's Backend; the gateway's failure taxonomy is the provider story (`flow-provider-contract-and-capabilities`).
