---
job: JOB-02
capabilities: [CAP-004]
boundaries: [BND-01, BND-02, BND-04]
view: sequence
certainty: assumed
assumption: "Not yet exercised through a real interface. Realign ruling 2026-12-09 (reports/2026-12-09-interview-realign.md, Theme C) makes this the whole JOB-02 story: drift fails the build, then the Adopter reconciles owned declarations by hand. The reconcile chapter file is removed in this patch; its capabilities, boundaries, and failure path are the second chapter. CAP-031 (legacy CAP-402) is a JOB-02 capability whose startup failure stays cited on the relations chapter of flow-windowed-browsing."
---
# Flow: Drift Detection at Build

**Job:** JOB-02. The Adopter's schema evolves, and the admin refuses to build until declarations agree with the new truth.

**This file is the whole job.** The adopted reconcile workflow was `flow-schema-migration-reconcile`. That file is removed in this patch. Nothing in it is dropped here.

The consumer is the Adopter at the build, and the CI job that runs the same verdict. A Backend schema change is recaptured into the Snapshot. Derivation unifies owned declarations with that Snapshot. Agreement ships statically specialized artifacts. Disagreement is a build failure that names the stale declaration and its location. The Adopter then reconciles each item by hand. Scaffold is a one-time seed and is not re-run over owned files. The loop is build-time only: Operator data is untouched.

Meters that shape the story: the build stays air-gapped (NFC-11), and every failure names an exact location (NFC-12).

CAP-031's missing-relation-target failure is a launch assertion on the relations chapter of `flow-windowed-browsing`. It stays cited there. This job's story is the build refusing to ship.

## Chapter: Drift fails the build

**Capabilities:** CAP-004 (legacy CAP-104, Drift fails the build and points at the stale declaration).

**Boundaries:** BND-01 (B1 Introspection Frontends) for the recapture, BND-02 (B2 Snapshot Store) for the reviewable overwrite, BND-04 (B4 Derivation & Verification) for the offline unify.

**Kept from:** this file's detection sequence.

The correctness pillar's enforcement moment. A schema migration happened. The Adopter recaptures. The build refuses until owned declarations agree with truth.

```mermaid
sequenceDiagram
    actor A as Adopter
    participant B1 as B1 Introspection Frontend
    participant B2 as B2 Snapshot Store
    participant B4 as B4 Derivation & Verification

    Note over A: Backend schema migrated<br/>(e.g., a Field became optional)
    A->>B1: re-capture
    B1->>B2: overwrite Snapshot (reviewable diff)

    A->>B4: build (fully offline)
    B4->>B2: read Snapshot (file handoff)
    B4->>B4: unify owned declarations with Snapshot truth

    alt declarations agree with truth
        B4-->>A: statically specialized artifacts<br/>(typed Records, field identity, View derivations)
    else Drift detected
        B4-->>A: BUILD FAILURE naming the exact stale<br/>declaration and its location (NFC-12)
        Note over A: Fix guided declaration-by-declaration;<br/>the application cannot exist while stale.
    end
```

### Failure path — drift detection

Drift is a build failure. The message names the exact stale declaration and its location (NFC-12). The application cannot exist while the declarations are stale. The fix is guided declaration by declaration. The Snapshot overwrite is a reviewable diff. The build reads it by file handoff and does not touch the network.

## Chapter: Schema migration and declaration reconcile

**Capabilities:** CAP-004 (legacy CAP-104), the adopted workflow after the failure above. The v0.1.0 constitution named this accepted friction ("regenerate-and-reconcile") and left the steps unspecified. This chapter is those steps.

**Boundaries:** BND-01 for the only online act, BND-02 for the committed Snapshot, BND-04 for `check` and the build, which share one verdict.

**Absorbed from:** `flow-schema-migration-reconcile`.

```mermaid
sequenceDiagram
    actor AD as Adopter
    participant BE as Backend
    participant CLI as gpui-admin CLI
    participant SNAP as Schema Snapshot (committed)
    participant CHK as check / derivation verifier
    participant DECL as Owned declarations

    BE->>BE: Backend schema migrates (Adopter-initiated or external)
    AD->>CLI: introspect <source> (the only online act)
    CLI->>SNAP: overwrite machine-owned Snapshot (reviewable diff)
    AD->>AD: review the diff in version control

    AD->>CHK: build (or gpui-admin check --format json)
    CHK-->>AD: drift list: exact stale declaration + file:line per item (NFC-12)<br/>(removed field referenced · nullability vs required ·<br/>relation target gone · projection over vanished field)
    loop each drifted declaration
        AD->>DECL: reconcile by hand — update, relocate, or delete;<br/>Scaffold is NOT re-run on owned files (one-time seed only)
    end
    AD->>CHK: rebuild
    CHK-->>AD: clean — typed artifacts regenerate against new truth
```

### Failure path — reconcile

Reconciliation cannot be skipped. The build stays red until declarations agree. `check` and the build share one logic: two reporters, one verdict. CI runs `check`, so drift lands in the pipeline as well as on a laptop. The drift list names each item: a removed field still referenced, nullability against required, a relation target gone, a projection over a vanished field. Weak-truth changes surface with their conservative markers for review. Nothing here touches Operator data: this is a build-time-only loop.

## Failure paths

The job fails closed. A migrated schema that the declarations do not yet match produces a red build and a red `check`, each item at file and line. The Adopter updates, relocates, or deletes the owned declaration by hand. Scaffold does not regenerate over those files. When the declarations agree, typed artifacts regenerate against the new truth. Weak Schema Source truth stays visible as conservative markers. Operator records are outside this loop.
