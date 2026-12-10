# Connectivity state machine — pinned entities

Companion to `connectivity.meta.yaml`. Logical source: `architecture/resilience.md` (state machine owned by R1, surfaced by R5, CAP-064) and `flow-windowed-browsing` (chapter "Degraded connectivity and recovery"). The module is `crates/gpui-admin-core/src/provider/connectivity.rs`. There is one machine per Provider Binding; Backends never share state.

## States

`Healthy`, `Degraded`, `Unreachable`, exposed as `ConnectivityState`.

## Inputs

The machine reads only taxonomy outcomes of the binding's operations, plus optional probe results. It never inspects transport details.

- **Success** of any operation.
- **Retryable transport failure:** `DataError::Transport { retryable: true }`, from a read or from a write's dispatch.
- **Non-retryable transport failure:** `DataError::Transport { retryable: false }` (for example TLS verification failure or a refused downgrade).
- Every other outcome (`Unauthenticated`, `Forbidden`, `NotFound`, `UnsupportedQuery`, `Provider`, `Validation`, `Conflict`, and a deliberate cancellation) proves the Backend answered or the client chose to stop; it does not change the state.

## Transitions

| From | Input | To |
| :--- | :--- | :--- |
| Healthy | retryable transport failure | Degraded |
| Healthy, Degraded | non-retryable transport failure | Unreachable |
| Degraded | three consecutive transport failures, or no success for 15 s | Unreachable |
| Degraded | success | Healthy |
| Unreachable | success (probe or operation) | Healthy, then the global staleness pass |

The thresholds (three failures, 15 s) are tunable defaults.

## Probing

While `Degraded` or `Unreachable`, the machine schedules recovery probes with backoff starting at 1 s and doubling to a 30 s cap. A Provider that implements the optional `ConnectivityProbe` trait (`ping() -> Result<Duration, DataError>`; the PostgreSQL Provider runs `SELECT 1`) is probed directly; otherwise the next observed query refetch is the probe. `ConnectivityProbe` is an additive core trait outside the pinned Provider entities; implementing it is optional and changes no Conformance Obligation.

## Outputs

- **State observation.** The Gateway exposes the binding's current state and a change subscription that completes under any executor. The Shell renders a persistent, non-modal Connectivity State indicator per Backend and marks only Panels bound to that binding (`shell.md`).
- **Reads while not Healthy.** Warm query entries keep serving their rows, marked stale; a failed window region renders a placeholder with retry.
- **Writes while Unreachable.** The Gateway fails a dispatch fast, without contacting the Backend, with `DataError::Transport { retryable: true }` whose source names the unreachable state; the Mutation Coordinator settles it into the preserved-input retry state (CAP-021). Core never retries a write, and there is no durable offline queue.
- **Recovery.** Leaving `Unreachable` marks every warm query of that binding's Replicas stale; observed ones refetch while serving stale rows (the change-feed reconnect rule). Automatic reconvergence beyond that pass is P1 (CAP-050).
