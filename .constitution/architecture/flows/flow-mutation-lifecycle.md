---
job: JOB-05
capabilities: [CAP-011, CAP-018, CAP-019, CAP-020, CAP-021, CAP-022, CAP-023, CAP-024, CAP-025, CAP-026, CAP-027, CAP-028]
boundaries: [BND-06, BND-07, BND-08, BND-09, BND-10, BND-11, BND-12, BND-14, BND-15]
view: sequence
certainty: assumed
assumption: "Not yet exercised through a real interface. Realign ruling 2026-12-09 (reports/2026-12-09-interview-realign.md, Theme C) makes this the whole JOB-05 story. Form rendering, the mid-edit warning, and object-upload ordering (dispatch-time, object-first, best-effort cleanup, the PB-2 ruling) are chapters. Draft persistence is its own chapter and stays outside the mutation lifecycle. CAP-049 stays cited on flow-provider-contract-and-capabilities. flow-form-rendering-and-validation, flow-draft-persistence, flow-mid-edit-drift-warning, and flow-object-upload-lifecycle are removed. Their sections remain."
---
# Flow: Mutation Lifecycle (Create / Edit / Delete)

**Job:** JOB-05. The Operator corrects records with immediate visibility, a moment to revoke, and no silent loss on failure.

**This file is the whole job.** `flow-form-rendering-and-validation`, `flow-draft-persistence`, `flow-mid-edit-drift-warning`, and `flow-object-upload-lifecycle` are removed. Their capabilities, boundaries, and failure paths stay as named sections below. Draft persistence is a chapter of this file and is outside the lifecycle. That separation is the point of the source, and it stays visible. Object-upload ordering lives here. CAP-049 (legacy CAP-608) stays cited on `flow-provider-contract-and-capabilities`, in the section "Object store port (CAP-049)", which points back at the upload chapter below.

The consumer is the Operator in an Edit, or in a Quick Edit cell that rides the same lifecycle with the row as the feedback surface. The form renders from owned declarations and validates at the field as they type. Each pause writes a Draft to local state. That write is not a mutation, is not dispatched, and is not a state of the lifecycle. If the Record changes on the Backend while the form is dirty, a non-blocking warning appears. Save is the moment the lifecycle starts: stage a Pending Change, reflect it within one frame, offer undo, and dispatch only after the Undo Window elapses. A file or image field, when an Object Store is configured, uploads at that dispatch, and the record write carries the reference only after the bytes have landed. Delete asks for explicit confirmation before staging, and the Undo Window still covers regret after that confirmation.

Meters that shape the story: one-frame optimistic visibility (NFC-03) and preserved input on failure (NFC-21). Last-write-wins is the accepted residual, bounded by the mid-edit warning, and upgraded where the Backend offers conditional update (CAP-026, P1).

## Chapter: Form rendering, input catalog, and validation

**Capabilities:** CAP-027 (legacy CAP-312, declaration-derived input catalog, including exact-decimal numbers and Object-Store-backed file and image inputs), CAP-011 (legacy CAP-211, type-faithful temporal rendering; a JOB-03 presentation beat inside the same form), CAP-018 (legacy CAP-301, entry-time validation), CAP-022 (legacy CAP-305, Backend validation overrides the client verdict).

**Boundaries:** BND-10 (R4 Registry, derived artifacts), BND-12 (R6 View & Form Engine). The configured Object Store is reached later, through the upload chapter, and only when the save is dispatched.

**Absorbed from:** `flow-form-rendering-and-validation`.

The read-side companion of the lifecycle chapter. Build time materialized widget inference from Snapshot truth as explicit owned declarations, and derivation verified them against that truth. Drift at that step is a build failure (`flow-drift-detection-at-build`).

```mermaid
sequenceDiagram
    participant R6 as R6 View & Form Engine
    participant R4 as R4 Registry (derived artifacts)
    participant OS as Object Store (when configured)
    actor O as Operator

    Note over R4,R6: build time: Scaffolder materialized widget inference<br/>from Snapshot truth as explicit owned declarations;<br/>B4 verified them against that truth (Drift = build failure)

    R4->>R6: mount form from declaration (widgets, rules, layout sections)
    loop each Field on entry
        R6->>R6: render per catalog — exact-decimal Number for exact-numeric<br/>truth; temporal kinds type-faithfully (instants in machine zone,<br/>Adopter override honored; naive/date-only verbatim, zone-nature marked)
        O->>R6: input
        alt parse fails
            R6-->>O: typed error at the field edge; raw input preserved
        else declarative rule fails (required/bounds/length/pattern/membership)
            R6-->>O: rule message at the field; value kept
        else Adopter closure rule fails
            R6-->>O: closure message at the field; value kept
        else valid
            R6->>R6: typed value held for submission assembly
        end
    end

    O->>R6: save → Mutation lifecycle chapter in this flow
    Note over R6: Backend validation arriving later lands on the exact Field<br/>and OVERRIDES any client verdict (CAP-305 precedence)

    note over R6,OS: file/image Fields route through the Object upload<br/>ordering chapter in this flow when an Object Store is configured;<br/>reference-as-text inputs when it is not
```

### Failure path — form validation

Every validation layer fails soft at its own field, and the input is preserved. No layer blocks an unrelated field. A parse failure keeps the raw input. A declarative rule or an Adopter closure keeps the value and shows its message. Widget inference that diverges from Snapshot truth is a build failure, not a runtime surprise. An unconfigured Object Store degrades file and image inputs to reference-as-text, honestly, rather than hiding or faking them. Backend validation that arrives later lands on the exact Field and overrides the client verdict (CAP-022).

## Chapter: Draft persistence (outside the mutation lifecycle)

**Capabilities:** CAP-025 (legacy CAP-309, local Draft persistence, P0). Adjacent to NFC-21 and NFC-22.

**Boundaries:** BND-12, BND-15 (R9 Local State Store), BND-08 (R2 Resource Replica, compared only at restoration), BND-11 (R5 Workspace Shell, which remounts the Edit panel).

**Absorbed from:** `flow-draft-persistence`.

This chapter is outside the mutation lifecycle. A Draft is operator input persisted locally. It is never dispatched. It never crosses the Provider Gateway. It meets Backend truth only at restoration, through the mid-edit drift warning (CAP-023). Backend-confirmed save and explicit discard are the only clears (ruling T3, `reports/2026-12-10-interview-techspec.md`). Discard clears at once. Save marks the Draft submitted and persists it immediately; the Draft is deleted only when the Backend confirms the change; revocation in the Undo Window returns it to active; a rejection keeps it. After a crash a submitted Draft restores, and it is deleted silently when Backend truth already equals it. A crash inside the Undo Window therefore never loses typed input.

```mermaid
sequenceDiagram
    actor O as Operator
    participant R6 as R6 View & Form Engine
    participant R9 as R9 Local State Store
    participant R2 as R2 Resource Replica
    participant R5 as R5 Workspace Shell

    O->>R6: types into Edit form (dirty tracking active)
    R6->>R9: debounced persist Draft {resource, record_id, typed values}
    Note over R9: same envelope family as layout state;<br/>no credentials, no wholesale Record copies beyond<br/>the edited Field values themselves

    alt session continues
        Note over R6,R9: Draft kept until confirmed save or discard
    else crash / quit mid-edit
        Note over O,R6: relaunch (<500ms, NFC-02)
        O->>R5: reopen the Record (Workspace restore or navigation)
        R5->>R6: mount Edit Panel
        R6->>R9: fetch Draft for (resource, record_id)
        alt Draft exists
            R9-->>R6: restore verbatim (parse-preserving state incl.<br/>values that failed domain rules)
            R6->>R2: compare against current backend truth
            alt Record changed since drafting
                R6-->>O: Draft restored AND mid-edit drift warning shown<br/>(what changed on the Backend while you were away)
            else unchanged
                R6-->>O: Draft restored silently
            end
        else no Draft
            R6-->>O: fresh form
        end
    end

    O->>R6: confirm save (enters the Mutation lifecycle chapter)
    R6->>R9: mark Draft submitted (persisted immediately)
    Note over R6,R9: Backend confirms → delete Draft · revoke → Draft active again · rejection → Draft kept
    O->>R6: or explicit discard
    R6->>R9: delete Draft
```

### Failure path — drafts

Draft writes are best-effort local I/O. A failed write degrades to the pre-framework status quo (typed work lives in the open form only) and never blocks typing. A Draft for a deleted Record is dropped at restoration with a notice. Drafts never cross the Provider Gateway; offline drafting works identically. Restoration is verbatim, including values that failed domain rules. If the Record changed while the Draft was stored, restoration also shows the mid-edit drift warning.

## Chapter: Mid-edit drift warning

**Capabilities:** CAP-023 (legacy CAP-306, a non-blocking warning when an edited Record changes on the Backend), CAP-026 (legacy CAP-307, P1, conditional update where the Backend cooperates).

**Boundaries:** BND-12, BND-08, BND-06.

**Absorbed from:** `flow-mid-edit-drift-warning`.

Pure client-side protection requiring zero Backend cooperation: the form observes its Record's truth in the Replica. The warning bounds the accepted last-write-wins residual (RSK-06). CAP-026 upgrades that residual where the Backend cooperates.

```mermaid
sequenceDiagram
    actor O as Operator
    participant R6 as R6 View & Form Engine (Edit form, dirty)
    participant R2 as R2 Resource Replica
    participant R1 as R1 Provider Gateway
    participant BE as Backend

    O->>R6: editing (form dirty)
    R6->>R2: observing the Record's truth

    par concurrent change lands
        BE-->>R1: change feed event (Capability)<br/>OR staleness refetch result
        R1-->>R2: install new Record truth (last-write-wins)
    end

    R2-->>R6: change notification for observed Record
    R6->>R6: dirty + truth changed beneath loaded baseline?
    R6-->>O: non-blocking banner: "changed on the Backend"<br/>with view-changes affordance — editing continues (CAP-306)

    alt Operator saves anyway
        Note over R6: sparse patch limits the blast radius to<br/>dirty Fields only; outcome is last-write-wins<br/>(PRD-accepted) unless conditional-update<br/>Capability exists (P1, CAP-307)
    end
```

### Failure path — mid-edit drift

The warning is non-blocking. Editing continues, and a view-changes affordance is offered (CAP-023). A save that proceeds anyway sends a sparse patch of dirty Fields only. The outcome is last-write-wins unless the conditional-update Capability is present (CAP-026, P1). The same warning is what a restored Draft shows when the Record moved while the Operator was away.

## Chapter: Mutation lifecycle

**Capabilities:** CAP-018 (legacy CAP-301, typed forms and entry-time validation, continued at save as cross-field validation), CAP-019 (legacy CAP-302, honest optimistic presentation), CAP-020 (legacy CAP-303, the Undo Window; revoked means never sent; duration is Adopter-configurable per Resource), CAP-021 (legacy CAP-304, rejection preserves input, retry or discard), CAP-022 (legacy CAP-305, Backend validation lands on the exact Field), CAP-024 (legacy CAP-308, destructive actions require explicit confirmation before staging), CAP-028 (legacy CAP-310, P1, Quick Edit rides this same lifecycle with the row as the feedback surface). Supports NFC-03 and NFC-21.

**Boundaries:** BND-12, BND-09 (R3 Mutation Coordinator), BND-08, BND-11, BND-06.

**Kept from:** this file's dispatch sequence. The Draft write in the first note is the draft chapter above, not a lifecycle state. File and image fields at dispatch are the upload chapter below.

Staged, then in-flight, then settled. The Undo Window makes the common regret path a non-event: revoke removes the overlay and sends nothing.

```mermaid
sequenceDiagram
    actor O as Operator
    participant R6 as R6 View & Form Engine
    participant R3 as R3 Mutation Coordinator
    participant R2 as R2 Resource Replica
    participant R5 as R5 Workspace Shell
    participant R1 as R1 Provider Gateway
    participant BE as Backend

    O->>R6: edit Fields (each keystroke: parse → rules — declarative<br/>core set + Adopter closures; typed value preserved even when<br/>a rule fails; Draft debounced to R9 — Draft chapter in this flow,<br/>outside this lifecycle)
    O->>R6: save
    R6->>R6: cross-field validation over typed values
    R6->>R3: mutation intent (sparse patch: dirty Fields only,<br/>+ previous state)

    R3->>R2: stage overlay (Pending Change)
    R2-->>R6: view reflects change within one frame (NFC-03)
    Note over R6: pending CREATE renders in a provisional band —<br/>never faked into a server-ordered position (CAP-302)
    R3->>R5: undo affordance visible (Undo Window running)

    Note over O,R5: DELETE path additionally requires explicit confirmation<br/>BEFORE staging (CAP-308) — confirmation gates intent,<br/>the Undo Window still guards regret after it

    alt Operator revokes during Undo Window
        O->>R5: undo
        R5->>R3: revoke
        R3->>R2: remove overlay (subtraction; truth restored)
        Note over R3,BE: NOTHING was ever dispatched (CAP-303)
    else window elapses
        R3->>R3: per-Record FIFO (await prior settlement if any)
        R3->>R1: dispatch
        R1->>BE: mutation
        alt confirmed
            BE-->>R1: canonical result
            R1-->>R3: settled: confirmed
            R3->>R2: install truth; graduate & clear overlay;<br/>membership-affecting? mark queries stale → refetch
        else Backend field validation
            BE-->>R1: per-field rejection
            R1-->>R3: settled: field-validation (typed per Field)
            R3->>R2: roll back overlay (subtraction)
            R3->>R6: errors land on the exact Fields (CAP-305)
        else other rejection / transport failure
            R1-->>R3: settled: failed (taxonomy)
            R3->>R2: roll back overlay
            alt originating form still open
                R3->>R6: preserved input + retry/discard in place
            else form closed
                R3->>R5: notification with preserved input,<br/>retry / edit / discard (CAP-304)
                Note over R5: failed CREATE stays in the provisional<br/>band in an error state — the band doubles<br/>as the failure surface
            end
        end
    end
```

### Failure path — mutation lifecycle

Revoke during the Undo Window subtracts the overlay and dispatches nothing (CAP-020). Delete confirmation gates intent before staging, and the Undo Window still covers regret after confirmation (CAP-024). A pending create renders in a provisional band and is not placed in a server-ordered position (CAP-019). Per-Record FIFO waits for a prior settlement on that Record before dispatch. Field validation rolls the overlay back by subtraction and lands errors on the exact Fields, overriding the client verdict (CAP-022). Any other rejection or transport failure rolls the overlay back. An open form keeps the input and offers retry or discard in place. A closed form raises a shell notification with the input preserved and the same retry, edit, or discard choices (CAP-021). A failed create stays in the provisional band in an error state, and that band is the failure surface. Quick Edit uses this lifecycle with the row as the feedback surface and does not open an Edit panel (CAP-028).

A save attempted while the Backend is unreachable, before this dispatch, fails fast in the degraded chapter of `flow-windowed-browsing`. This chapter is the path after a dispatch has been handed to the gateway.

## Chapter: Object upload ordering

**Capabilities:** The ordering of CAP-049 (legacy CAP-608). The capability stays cited on `flow-provider-contract-and-capabilities` ("Object store port (CAP-049)"), because the port is an Adopter-owned egress. This chapter is the Operator-facing order inside dispatch.

**Boundaries:** BND-12, BND-09, BND-08, BND-07 (R10 Object Store Port), BND-06, BND-11, BND-14 (R8 Diagnostics & Logging, orphan report). The external Object Store is the configured store behind BND-07.

**Absorbed from:** `flow-object-upload-lifecycle`.

Ordering invariant, the PB-2 ruling (object-first inside the staged lifecycle): a committed Record never carries a dangling reference. Bytes land before the record write; every failure path either lands nothing or leaves an object that is cleaned up best-effort or reported as a possible orphan. Upload begins at dispatch, after the Undo Window, so revocation leaves no uploaded object. Unconfigured, the field degrades to a reference-as-text input and this chapter does not run.

```mermaid
sequenceDiagram
    actor O as Operator
    participant R6 as R6 View & Form Engine
    participant R3 as R3 Mutation Coordinator
    participant R2 as R2 Resource Replica
    participant R5 as R5 Workspace Shell
    participant R10 as R10 ObjectStore Port
    participant OS as Object Store (configured)
    participant R1 as R1 Provider Gateway
    participant BE as Backend

    Note over O,R6: unconfigured app → Field degrades to<br/>reference-as-text input; this chapter never runs

    O->>R6: attach file/image in form
    O->>R6: save
    R6->>R3: mutation intent (reference Field staged as pending-upload)

    R3->>R2: stage overlay (Pending Change)
    alt Operator revokes during Undo Window
        R3->>R3: revoke — nothing dispatched, nothing uploaded
    else window elapses
        R3->>R10: put object (bytes; progress surfaced to R6)
        R10->>OS: upload
        alt upload succeeds
            OS-->>R10: object reference (key/URL)
            R10-->>R3: reference bound into patch
            R3->>R1: dispatch record mutation carrying reference
            alt confirmed
                R1-->>R3: settled: confirmed
            else record definitely rejected
                R1-->>R3: settled: failed
                R3->>R2: roll back overlay (subtraction — replica truth intact)
                R3->>R10: best-effort delete of uploaded object
                R10->>OS: cleanup delete
                Note over R3,OS: cleanup failure is NOT silent: logged to R8<br/>diagnostics as an orphaned-object report.<br/>Scoped exception to subtraction-only rollback:<br/>compensating action on infrastructure, never on records
            else outcome unknown (lost acknowledgement / transport failure after dispatch)
                R1-->>R3: settled: failed, commit not ruled out
                R3->>R2: roll back overlay (subtraction — replica truth intact)
                R3->>R10: keep uploaded object (no delete)
                Note over R3,OS: the Backend may have committed the reference:<br/>the object stays and R8 records a possible orphan by key<br/>until reconciliation proves the write did not commit
            end
        else upload fails
            R10-->>R3: object error (taxonomy)
            R3->>R2: roll back overlay
            R3->>R5: failure event → preserved input + retry/discard (CAP-304)
            R3->>R6: form state refreshed from overlay rollback
            Note over R3,BE: NO record dispatch occurred — Backend untouched
        end
    end
```

### Failure path — object upload

Revoke during the Undo Window dispatches nothing and uploads nothing. Upload failure rolls the overlay back, preserves input, offers retry or discard (CAP-021), refreshes the form from the rollback, and does not dispatch the record. The Backend is untouched. A definite Record rejection after a successful upload rolls the overlay back by subtraction, so replica truth stays intact, and asks the object port for a best-effort delete. That delete is a compensating action on infrastructure, not on records. A cleanup failure is logged to BND-14 as an orphaned-object report. When the Record write was sent but its outcome is unknown, because the acknowledgement was lost or the transport failed after dispatch, the Backend may already hold the reference: the overlay still rolls back, but the object is kept and reported to BND-14 as a possible orphan until reconciliation proves the write did not commit (operator ruling T2, synthesis A3 in `reports/2026-12-10-interview-techspec.md`). A crash between upload success and record settlement leaves an orphaned object discoverable via R8's orphan report sweep. It can never leave a committed Record pointing at nothing.

## Failure paths

Typing fails soft per field, and the input stays. A Draft write that fails leaves the work in the open form. A Draft for a deleted Record is dropped with a notice. A concurrent Backend change while the form is dirty shows a non-blocking warning, and a later save is last-write-wins unless conditional update is declared. After save, revoke sends nothing. Delete confirms before staging. Dispatch is per-Record FIFO. Field errors return to the exact Fields. Any other rejection preserves the input on the open form or, if the form is gone, on a shell notification. File and image bytes upload at dispatch, after the Undo Window, and before the record write. Upload failure leaves the Backend untouched. A later definite record rejection best-effort deletes the object and reports an orphan when that delete fails; an unknown record outcome keeps the object and reports it as a possible orphan. Unconfigured, the field is reference-as-text and the upload chapter does not run.
