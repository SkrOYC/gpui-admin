---
job: JOB-01
capabilities: [CAP-059, CAP-060]
boundaries:
  - BND-01
  - BND-02
  - BND-03
  - BND-04
  - BND-06
  - BND-07
  - BND-08
  - BND-09
  - BND-10
  - BND-11
  - BND-12
  - BND-13
  - BND-14
  - BND-15
view: sequence
certainty: assumed
assumption: "Migrated from markdown; not yet exercised by an integration test. Job is JOB-01 because the flow is the stand-up journey: the public showcase (CAP-059, legacy CAP-1001) and the 30-minute getting-started path (CAP-060, legacy CAP-1002). The migration matcher only recognized three-digit capability ids, so this file had been left citing CAP-000. Boundaries include R10 because the same flow's showcase note composes every runtime container; the sequence label says R1–R9."
---
# Flow: Adopter Onboarding & Showcase

**Mapping:** CAP-1001 (public showcase demonstrating every P0 capability against the verified Backend), CAP-1002 (fresh install → working admin over the Adopter's own Schema Source in under 30 minutes).

The adoption funnel as an executable journey. Every minute is architecture-relevant: each step leans on a container designed to make it short.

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
