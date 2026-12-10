# Spike Report: GA-F006 Incremental Build Budget at Envelope Scale

## Effort budget

- **Budget:** 2 points, the effort on ticket GA-F006. Research stops when the question is answered or the budget is spent, whichever comes first.
- **Spent:** fill during execution, in points, with one line on what was cut if the budget ran out.

## 1. Context & Objective
- **Triggering upstream file/section:** `.constitution/architecture/risks.md` RSK-05; `.constitution/prd/constraints.md` NFC-10 (<30 s single-declaration incremental rebuild); `.constitution/tech-spec/guidelines.md` perf trend gates
- **Target:** Cold and incremental build times of a synthetic ~200-resource Snapshot + scaffold corpus through the derivation engine; identification of regeneration fan-out (does one declaration change rebuild one derivation unit or many); definition of the CI trend metric.

## 2. Codebase Baseline
- **Current State:** [To be completed during execution — timings on the GA-F002 engine at reference hardware]
- **Discovered Constraints:** [To be completed during execution]

## 3. Options & Trade-offs
- [To be completed during execution — derivation-boundary options with measured deltas]

## 4. Execution Directives
- **Chosen Option:** [To be completed during execution]
- **Why it fits:** [To be completed during execution]
- **Downstream Backlog Impact:** [To be completed during execution — expected: derivation-boundary follow-up tickets, CI trend-gate ticket in the deferred launch epic]
