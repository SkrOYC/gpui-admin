//! Per-binding connectivity state machine, recovery probing, and the
//! connectivity-enforcing [`ProviderGateway`] (`tech-spec/contracts/connectivity.md`).
//!
//! The machine reads only values from the Provider error taxonomy. It never
//! inspects transport implementations, and one machine belongs to exactly one
//! Provider Binding.

use std::fmt;
use std::future::{Future, poll_fn};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

use super::capabilities::Capabilities;
use super::error::{DataError, MutationError};
use super::query::{GetListParams, GetListResult};
use super::traits::{BulkResult, DataProvider};
use super::types::{Resource, UpdatePatch};

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Connectivity condition of the link to one Backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectivityState {
    /// Operations are reaching the Backend normally.
    Healthy,
    /// Retryable transport failures indicate a degraded link, but the Backend
    /// may still answer operations.
    Degraded,
    /// The link is considered unreachable. Writes fail fast before contacting
    /// the Backend; reads and probes may still attempt recovery.
    Unreachable,
}

impl fmt::Display for ConnectivityState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Healthy => f.write_str("Healthy"),
            Self::Degraded => f.write_str("Degraded"),
            Self::Unreachable => f.write_str("Unreachable"),
        }
    }
}

/// Tunable connectivity thresholds and probe backoff defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ConnectivityConfig {
    /// Number of consecutive transport failures that moves `Degraded` to
    /// `Unreachable` (default: 3, counting the failure that entered `Degraded`).
    pub degraded_failure_threshold: u32,
    /// Time in `Degraded` without a success after which the machine moves to
    /// `Unreachable` (default: 15 seconds).
    pub degraded_timeout: Duration,
    /// Initial recovery-probe backoff (default: 1 second).
    pub probe_initial_backoff: Duration,
    /// Maximum recovery-probe backoff (default: 30 seconds).
    pub probe_max_backoff: Duration,
}

impl Default for ConnectivityConfig {
    fn default() -> Self {
        Self {
            degraded_failure_threshold: 3,
            degraded_timeout: Duration::from_secs(15),
            probe_initial_backoff: Duration::from_secs(1),
            probe_max_backoff: Duration::from_secs(30),
        }
    }
}

/// Taxonomy-only input to the connectivity machine.
///
/// Raw transport details deliberately have no representation here. The only
/// transport distinction the machine may observe is the taxonomy's retryable
/// bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectivityOutcome {
    /// Any operation completed successfully.
    Success,
    /// `DataError::Transport { retryable: true, .. }`.
    RetryableTransport,
    /// `DataError::Transport { retryable: false, .. }`.
    NonRetryableTransport,
    /// Every other taxonomy outcome. These outcomes prove that the Backend
    /// answered, or that the failure is unrelated to connectivity, and leave
    /// the machine unchanged.
    Unaffected,
    /// The client deliberately cancelled the operation. Cancellation leaves
    /// connectivity state, failure counters, and the degraded timer unchanged.
    Cancelled,
}

impl ConnectivityOutcome {
    /// Classifies a read or probe result without inspecting its transport source.
    #[must_use]
    pub fn from_data_result<T>(result: &Result<T, DataError>) -> Self {
        match result {
            Ok(_) => Self::Success,
            Err(DataError::Transport {
                retryable: true, ..
            }) => Self::RetryableTransport,
            Err(DataError::Transport {
                retryable: false, ..
            }) => Self::NonRetryableTransport,
            Err(
                DataError::Unauthenticated
                | DataError::Forbidden
                | DataError::NotFound
                | DataError::UnsupportedQuery { .. }
                | DataError::Provider(_),
            ) => Self::Unaffected,
        }
    }

    /// Classifies a mutation result without inspecting its transport source.
    #[must_use]
    pub fn from_mutation_result<T, R: Resource>(result: &Result<T, MutationError<R>>) -> Self {
        match result {
            Ok(_) => Self::Success,
            Err(MutationError::Data(DataError::Transport {
                retryable: true, ..
            })) => Self::RetryableTransport,
            Err(MutationError::Data(DataError::Transport {
                retryable: false, ..
            })) => Self::NonRetryableTransport,
            Err(
                MutationError::Data(
                    DataError::Unauthenticated
                    | DataError::Forbidden
                    | DataError::NotFound
                    | DataError::UnsupportedQuery { .. }
                    | DataError::Provider(_),
                )
                | MutationError::Validation(_)
                | MutationError::Conflict,
            ) => Self::Unaffected,
        }
    }

    /// Classifies a bulk mutation result without inspecting transport sources.
    ///
    /// A whole-request `Err` is classified exactly like a singular mutation.
    /// For a per-item [`BulkResult`], transport failures remain connectivity
    /// inputs even when a Provider used its loop fallback and reported them
    /// per item. Non-retryable transport wins over retryable transport,
    /// transport wins over success, and non-transport per-item failures alone
    /// are unaffected.
    #[must_use]
    pub fn from_bulk_mutation_result<T, R: Resource>(
        result: &Result<BulkResult<R, T>, MutationError<R>>,
    ) -> Self {
        let Ok(bulk) = result else {
            return Self::from_mutation_result(result);
        };

        let mut retryable_transport = false;
        let mut non_retryable_transport = false;
        for (_, error) in &bulk.errors {
            match error {
                MutationError::Data(DataError::Transport {
                    retryable: true, ..
                }) => retryable_transport = true,
                MutationError::Data(DataError::Transport {
                    retryable: false, ..
                }) => non_retryable_transport = true,
                MutationError::Data(
                    DataError::Unauthenticated
                    | DataError::Forbidden
                    | DataError::NotFound
                    | DataError::UnsupportedQuery { .. }
                    | DataError::Provider(_),
                )
                | MutationError::Validation(_)
                | MutationError::Conflict => {}
            }
        }

        if non_retryable_transport {
            Self::NonRetryableTransport
        } else if retryable_transport {
            Self::RetryableTransport
        } else if !bulk.ok.is_empty() || bulk.errors.is_empty() {
            Self::Success
        } else {
            Self::Unaffected
        }
    }

    /// The explicit deliberate-cancellation input.
    #[must_use]
    pub const fn cancellation() -> Self {
        Self::Cancelled
    }

    /// The explicit input for taxonomy outcomes that do not affect connectivity.
    #[must_use]
    pub const fn unaffected() -> Self {
        Self::Unaffected
    }
}

/// One state change emitted by [`ConnectivityMachine`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ConnectivityTransition {
    /// State before the input.
    pub from: ConnectivityState,
    /// State after the input.
    pub to: ConnectivityState,
    /// Logical-clock timestamp at which the transition was recorded.
    pub at: Duration,
    /// Whether this transition is the `Unreachable -> Healthy` recovery that
    /// requires the binding's global staleness pass.
    pub recovered_from_unreachable: bool,
}

/// Logical-clock connectivity state machine for one Provider Binding.
///
/// The machine never reads a host clock. Time is advanced explicitly through
/// [`Self::advance`], [`Self::advance_to`], or the timestamped input methods.
/// Logical time is monotonic: a timestamp behind the current logical time does
/// not rewind the machine.
#[derive(Clone, Debug)]
pub struct ConnectivityMachine {
    config: ConnectivityConfig,
    state: ConnectivityState,
    now: Duration,
    degraded_since: Option<Duration>,
    consecutive_transport_failures: u32,
    recovery_epoch: u64,
    probe_next_delay: Duration,
    probe_due_at: Option<Duration>,
    probe_in_flight_since: Option<Duration>,
}

impl ConnectivityMachine {
    /// Creates a machine in `Healthy` state at logical time zero.
    #[must_use]
    pub fn new(config: ConnectivityConfig) -> Self {
        Self {
            config,
            state: ConnectivityState::Healthy,
            now: Duration::ZERO,
            degraded_since: None,
            consecutive_transport_failures: 0,
            recovery_epoch: 0,
            probe_next_delay: config.probe_initial_backoff,
            probe_due_at: None,
            probe_in_flight_since: None,
        }
    }

    /// The machine's tunable configuration.
    #[must_use]
    pub const fn config(&self) -> ConnectivityConfig {
        self.config
    }

    /// Current connectivity state.
    #[must_use]
    pub const fn state(&self) -> ConnectivityState {
        self.state
    }

    /// Current logical time.
    #[must_use]
    pub const fn now(&self) -> Duration {
        self.now
    }

    /// Logical timestamp at which the current `Degraded` episode started.
    #[must_use]
    pub const fn degraded_since(&self) -> Option<Duration> {
        self.degraded_since
    }

    /// Current count of consecutive transport failures in this degraded episode.
    ///
    /// The count includes the retryable failure that moved `Healthy` to
    /// `Degraded`, and resets on success.
    #[must_use]
    pub const fn consecutive_transport_failures(&self) -> u32 {
        self.consecutive_transport_failures
    }

    /// Number of `Unreachable -> Healthy` recoveries this machine has observed.
    ///
    /// A change in this epoch tells the caller to run the binding's global
    /// staleness pass.
    #[must_use]
    pub const fn recovery_epoch(&self) -> u64 {
        self.recovery_epoch
    }

    /// Advances logical time by `delta`, applying the degraded timeout rule.
    pub fn advance(&mut self, delta: Duration) -> Option<ConnectivityTransition> {
        self.advance_to(self.now.saturating_add(delta))
    }

    /// Advances logical time to `now`, applying the degraded timeout rule.
    ///
    /// If `now` is behind the current logical time, the machine does not rewind;
    /// it evaluates the timeout at its current time instead.
    pub fn advance_to(&mut self, now: Duration) -> Option<ConnectivityTransition> {
        self.now = self.now.max(now);
        if self.state != ConnectivityState::Degraded {
            return None;
        }
        let entered = self.degraded_since?;
        if self.now.saturating_sub(entered) < self.config.degraded_timeout {
            return None;
        }
        Some(self.transition_to(ConnectivityState::Unreachable))
    }

    /// Records one taxonomy outcome at the current logical time.
    pub fn record_outcome(
        &mut self,
        outcome: ConnectivityOutcome,
    ) -> Option<ConnectivityTransition> {
        match outcome {
            ConnectivityOutcome::Success => match self.state {
                ConnectivityState::Healthy => {
                    self.consecutive_transport_failures = 0;
                    None
                }
                ConnectivityState::Degraded | ConnectivityState::Unreachable => {
                    Some(self.transition_to(ConnectivityState::Healthy))
                }
            },
            ConnectivityOutcome::RetryableTransport => match self.state {
                ConnectivityState::Healthy => {
                    self.consecutive_transport_failures = 1;
                    Some(self.transition_to(ConnectivityState::Degraded))
                }
                ConnectivityState::Degraded => {
                    self.consecutive_transport_failures =
                        self.consecutive_transport_failures.saturating_add(1);
                    if self.consecutive_transport_failures >= self.config.degraded_failure_threshold
                    {
                        Some(self.transition_to(ConnectivityState::Unreachable))
                    } else {
                        None
                    }
                }
                ConnectivityState::Unreachable => None,
            },
            ConnectivityOutcome::NonRetryableTransport => match self.state {
                ConnectivityState::Healthy | ConnectivityState::Degraded => {
                    Some(self.transition_to(ConnectivityState::Unreachable))
                }
                ConnectivityState::Unreachable => None,
            },
            ConnectivityOutcome::Unaffected | ConnectivityOutcome::Cancelled => None,
        }
    }

    /// Advances logical time to `now` and then records one taxonomy outcome.
    ///
    /// The returned vector usually has zero or one entry. It can contain two
    /// entries when the timeout fires before the outcome (for example an
    /// operation succeeds after fifteen seconds in `Degraded`, producing
    /// `Degraded -> Unreachable` immediately followed by recovery).
    pub fn record_outcome_at(
        &mut self,
        outcome: ConnectivityOutcome,
        now: Duration,
    ) -> Vec<ConnectivityTransition> {
        let mut transitions = Vec::new();
        if let Some(timeout) = self.advance_to(now) {
            transitions.push(timeout);
        }
        if let Some(transition) = self.record_outcome(outcome) {
            transitions.push(transition);
        }
        transitions
    }

    /// Logical time at which the next recovery probe is due, or `None` when the
    /// machine is `Healthy` or a probe is currently in flight.
    #[must_use]
    pub const fn next_probe_due(&self) -> Option<Duration> {
        if matches!(self.state, ConnectivityState::Healthy) || self.probe_in_flight_since.is_some()
        {
            None
        } else {
            self.probe_due_at
        }
    }

    /// Whether a probe is due at the machine's current logical time.
    #[must_use]
    pub fn probe_due(&self) -> bool {
        match self.next_probe_due() {
            Some(due) => due <= self.now,
            None => false,
        }
    }

    /// Records dispatch of a recovery probe at the current logical time.
    ///
    /// Returns `false` when the machine is `Healthy` or another probe is still
    /// in flight. The schedule is advisory rather than a gate: callers should
    /// dispatch when [`Self::next_probe_due`] has arrived, while an explicit
    /// early probe is still a valid connectivity input.
    pub fn record_probe_dispatch(&mut self) -> bool {
        if matches!(self.state, ConnectivityState::Healthy) || self.probe_in_flight_since.is_some()
        {
            return false;
        }
        self.probe_in_flight_since = Some(self.now);
        self.probe_due_at = None;
        self.probe_next_delay = self.doubled_probe_delay();
        true
    }

    /// Records the taxonomy outcome of a recovery probe or an observed query
    /// refetch used as one.
    ///
    /// If connectivity remains unhealthy, the next probe is scheduled using the
    /// current backoff and that backoff doubles up to the configured cap. The
    /// first interval is reserved when connectivity becomes unhealthy; tracked
    /// probes consume it at dispatch time, while untracked observed refetches
    /// consume it when their result arrives. The schedule resets when the
    /// machine returns to `Healthy`.
    pub fn record_probe_result(
        &mut self,
        outcome: ConnectivityOutcome,
    ) -> Option<ConnectivityTransition> {
        let tracked_dispatch = self.probe_in_flight_since.take().is_some();
        let was_healthy = matches!(self.state, ConnectivityState::Healthy);
        let transition = self.record_outcome(outcome);
        if !matches!(self.state, ConnectivityState::Healthy) && !was_healthy {
            if !tracked_dispatch {
                // Entering Degraded or Unreachable already reserves the initial
                // backoff for the first probe. A tracked direct probe consumes
                // that reserved interval when dispatch is recorded; an
                // untracked observed refetch has no dispatch marker, so its
                // result is the point at which the reserved interval is known
                // to have been consumed. Move past it before choosing the gap
                // to the next refetch.
                self.probe_next_delay = self.doubled_probe_delay();
            }
            let delay = self.probe_next_delay;
            self.probe_due_at = Some(self.now.saturating_add(delay));
        }
        transition
    }

    /// Advances logical time to `now` and records a probe result.
    pub fn record_probe_result_at(
        &mut self,
        outcome: ConnectivityOutcome,
        now: Duration,
    ) -> Vec<ConnectivityTransition> {
        let mut transitions = Vec::new();
        if let Some(timeout) = self.advance_to(now) {
            transitions.push(timeout);
        }
        if let Some(transition) = self.record_probe_result(outcome) {
            transitions.push(transition);
        }
        transitions
    }

    fn transition_to(&mut self, to: ConnectivityState) -> ConnectivityTransition {
        let from = self.state;
        let at = self.now;
        let recovered_from_unreachable = matches!(from, ConnectivityState::Unreachable)
            && matches!(to, ConnectivityState::Healthy);

        self.state = to;
        match to {
            ConnectivityState::Healthy => {
                self.degraded_since = None;
                self.consecutive_transport_failures = 0;
                self.probe_next_delay = self.config.probe_initial_backoff;
                self.probe_due_at = None;
                self.probe_in_flight_since = None;
            }
            ConnectivityState::Degraded => {
                if matches!(from, ConnectivityState::Healthy) {
                    self.degraded_since = Some(at);
                    self.start_probe_schedule(at);
                }
            }
            ConnectivityState::Unreachable => {
                self.degraded_since = None;
                if matches!(from, ConnectivityState::Healthy) {
                    self.start_probe_schedule(at);
                }
            }
        }
        if recovered_from_unreachable {
            self.recovery_epoch = self.recovery_epoch.saturating_add(1);
        }

        ConnectivityTransition {
            from,
            to,
            at,
            recovered_from_unreachable,
        }
    }

    fn start_probe_schedule(&mut self, at: Duration) {
        self.probe_next_delay = self.config.probe_initial_backoff;
        self.probe_due_at = Some(at.saturating_add(self.config.probe_initial_backoff));
        self.probe_in_flight_since = None;
    }

    fn doubled_probe_delay(&self) -> Duration {
        let doubled = self
            .probe_next_delay
            .checked_mul(2)
            .unwrap_or(Duration::MAX);
        doubled.min(self.config.probe_max_backoff)
    }
}

impl Default for ConnectivityMachine {
    fn default() -> Self {
        Self::new(ConnectivityConfig::default())
    }
}

/// Monotonic logical-clock source used by [`ProviderGateway`].
///
/// Implementations report elapsed time since an arbitrary fixed epoch. The
/// clock must never move backwards.
pub trait ConnectivityClock: Send + Sync {
    /// Current elapsed logical time.
    fn now(&self) -> Duration;
}

/// Production clock backed by [`Instant`].
#[derive(Debug)]
pub struct MonotonicConnectivityClock {
    epoch: Instant,
}

impl MonotonicConnectivityClock {
    /// Creates a clock whose epoch is the current monotonic instant.
    #[must_use]
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
        }
    }
}

impl Default for MonotonicConnectivityClock {
    fn default() -> Self {
        Self::new()
    }
}

impl ConnectivityClock for MonotonicConnectivityClock {
    fn now(&self) -> Duration {
        self.epoch.elapsed()
    }
}

/// Manually advanced clock for deterministic tests and simulations.
#[derive(Debug, Default)]
pub struct ManualConnectivityClock {
    now: Mutex<Duration>,
}

impl ManualConnectivityClock {
    /// Creates a manual clock at logical time zero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Advances the clock by `delta`.
    pub fn advance(&self, delta: Duration) {
        let mut now = lock_unpoisoned(&self.now);
        *now = now.saturating_add(delta);
    }

    /// Advances the clock to `now`; older timestamps do not rewind it.
    pub fn advance_to(&self, now: Duration) {
        let mut current = lock_unpoisoned(&self.now);
        *current = (*current).max(now);
    }
}

impl ConnectivityClock for ManualConnectivityClock {
    fn now(&self) -> Duration {
        *lock_unpoisoned(&self.now)
    }
}

/// Error source used for fail-fast writes while connectivity is `Unreachable`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct UnreachableConnectivityError;

impl fmt::Display for UnreachableConnectivityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "connectivity state is Unreachable; write dispatch failed fast without contacting the Backend",
        )
    }
}

impl std::error::Error for UnreachableConnectivityError {}

fn unreachable_mutation<R: Resource>() -> MutationError<R> {
    MutationError::Data(DataError::transport(true, UnreachableConnectivityError))
}

/// Optional direct connectivity probe a Provider may implement.
///
/// This trait is additive and deliberately outside [`DataProvider`]. The
/// returned [`Duration`] is the observed probe latency. Implementations choose
/// their own minimal liveness operation (for example `SELECT 1`).
pub trait ConnectivityProbe: Send + Sync {
    /// Performs one lightweight connectivity probe.
    fn ping(&self) -> impl Future<Output = Result<Duration, DataError>> + Send;
}

struct GatewayShared {
    machine: ConnectivityMachine,
    version: u64,
    next_subscription_id: u64,
    wakers: Vec<(u64, Waker)>,
}

impl GatewayShared {
    fn new(config: ConnectivityConfig) -> Self {
        Self {
            machine: ConnectivityMachine::new(config),
            version: 0,
            next_subscription_id: 1,
            wakers: Vec::new(),
        }
    }
}

/// Executor-agnostic connectivity change subscription.
///
/// `changed()` uses ordinary wakers only: it contains no timer, thread,
/// runtime handle, or Tokio dependency. It can therefore be polled by GPUI,
/// Tokio, or the crate's minimal test `block_on` implementation.
pub struct ConnectivitySubscription {
    shared: Arc<Mutex<GatewayShared>>,
    id: u64,
    seen_version: u64,
}

impl ConnectivitySubscription {
    /// Current state, without consuming a pending change notification.
    #[must_use]
    pub fn current(&self) -> ConnectivityState {
        lock_unpoisoned(&self.shared).machine.state()
    }

    /// Waits for the next state transition and returns the latest state.
    ///
    /// If several transitions occur before the subscription is polled again,
    /// the latest state is returned once; intermediate values are observable
    /// through recovery hooks or operation-side transition results rather than
    /// queued here.
    pub async fn changed(&mut self) -> ConnectivityState {
        poll_fn(|cx| {
            let mut shared = lock_unpoisoned(&self.shared);
            if shared.version != self.seen_version {
                self.seen_version = shared.version;
                return Poll::Ready(shared.machine.state());
            }
            match shared.wakers.iter().position(|(id, _)| *id == self.id) {
                Some(position) => shared.wakers[position].1.clone_from(cx.waker()),
                None => shared.wakers.push((self.id, cx.waker().clone())),
            }
            Poll::Pending
        })
        .await
    }
}

impl fmt::Debug for ConnectivitySubscription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectivitySubscription")
            .field("current", &self.current())
            .finish_non_exhaustive()
    }
}

impl Drop for ConnectivitySubscription {
    fn drop(&mut self) {
        lock_unpoisoned(&self.shared)
            .wakers
            .retain(|(id, _)| *id != self.id);
    }
}

type RecoveryHook = Arc<dyn Fn(ConnectivityTransition) + Send + Sync>;

/// Connectivity-enforcing wrapper around one Provider instance.
///
/// Each gateway owns an independent [`ConnectivityMachine`]; constructing two
/// gateways never shares connectivity state even when they wrap identical
/// Provider types. Reads always reach the wrapped Provider and feed their
/// taxonomy outcome back to the machine. Writes fail fast while `Unreachable`
/// and otherwise are dispatched exactly once: core never retries a write.
pub struct ProviderGateway<P: DataProvider> {
    provider: P,
    clock: Arc<dyn ConnectivityClock>,
    shared: Arc<Mutex<GatewayShared>>,
    recovery_hooks: Mutex<Vec<RecoveryHook>>,
    observed_refetch_probe: AtomicBool,
}

impl<P: DataProvider> ProviderGateway<P> {
    /// Creates a gateway with default connectivity configuration, the monotonic
    /// production clock, and observed-refetch recovery probing.
    #[must_use]
    pub fn new(provider: P) -> Self {
        Self::with_config(provider, ConnectivityConfig::default())
    }

    /// Creates a gateway with the monotonic production clock and `config`.
    #[must_use]
    pub fn with_config(provider: P, config: ConnectivityConfig) -> Self {
        Self::with_clock_and_config(
            provider,
            Arc::new(MonotonicConnectivityClock::new()),
            config,
        )
    }

    /// Creates a gateway with `clock` and default connectivity configuration.
    #[must_use]
    pub fn with_clock(provider: P, clock: Arc<dyn ConnectivityClock>) -> Self {
        Self::with_clock_and_config(provider, clock, ConnectivityConfig::default())
    }

    /// Creates a gateway with `clock` and `config`.
    #[must_use]
    pub fn with_clock_and_config(
        provider: P,
        clock: Arc<dyn ConnectivityClock>,
        config: ConnectivityConfig,
    ) -> Self {
        Self {
            provider,
            clock,
            shared: Arc::new(Mutex::new(GatewayShared::new(config))),
            recovery_hooks: Mutex::new(Vec::new()),
            observed_refetch_probe: AtomicBool::new(true),
        }
    }

    /// Selects direct probing through [`ConnectivityProbe`] instead of using
    /// observed query refetches as probes.
    #[must_use]
    pub fn with_direct_probe(self) -> Self
    where
        P: ConnectivityProbe,
    {
        self.observed_refetch_probe.store(false, Ordering::Release);
        self
    }

    /// Whether recovery probing currently relies on observed query refetches
    /// rather than direct [`ConnectivityProbe::ping`] calls.
    #[must_use]
    pub fn uses_observed_refetches(&self) -> bool {
        self.observed_refetch_probe.load(Ordering::Acquire)
    }

    /// The wrapped Provider.
    #[must_use]
    pub const fn provider(&self) -> &P {
        &self.provider
    }

    /// Current connectivity state, first applying any elapsed timeout from the
    /// gateway clock.
    pub fn state(&self) -> ConnectivityState {
        self.advance_clock();
        lock_unpoisoned(&self.shared).machine.state()
    }

    /// Current recovery epoch, first applying any elapsed timeout from the
    /// gateway clock. A change in this value requires the binding's global
    /// staleness pass.
    pub fn recovery_epoch(&self) -> u64 {
        self.advance_clock();
        lock_unpoisoned(&self.shared).machine.recovery_epoch()
    }

    /// Logical time at which the next probe is due, if any.
    pub fn next_probe_due(&self) -> Option<Duration> {
        self.advance_clock();
        lock_unpoisoned(&self.shared).machine.next_probe_due()
    }

    /// Whether a recovery probe is due at the gateway clock's current time.
    pub fn probe_due(&self) -> bool {
        self.advance_clock();
        let now = self.clock.now();
        lock_unpoisoned(&self.shared)
            .machine
            .next_probe_due()
            .is_some_and(|due| due <= now)
    }

    /// Applies elapsed clock time to the machine, returning any transition
    /// caused by the degraded timeout.
    pub fn advance_clock(&self) -> Vec<ConnectivityTransition> {
        self.mutate_machine(|machine, now| machine.advance_to(now).into_iter().collect())
    }

    /// Subscribes to connectivity state changes without requiring any executor
    /// runtime.
    pub fn subscribe(&self) -> ConnectivitySubscription {
        let mut shared = lock_unpoisoned(&self.shared);
        let id = shared.next_subscription_id;
        shared.next_subscription_id = shared.next_subscription_id.saturating_add(1);
        ConnectivitySubscription {
            shared: Arc::clone(&self.shared),
            id,
            seen_version: shared.version,
        }
    }

    /// Registers a synchronous notification invoked for every
    /// `Unreachable -> Healthy` recovery transition.
    ///
    /// Hooks run after the machine lock has been released. They should be
    /// lightweight notification or scheduling hooks; the caller remains
    /// responsible for running the global staleness pass for the binding's
    /// Replicas.
    pub fn register_recovery_hook(
        &self,
        hook: impl Fn(ConnectivityTransition) + Send + Sync + 'static,
    ) {
        lock_unpoisoned(&self.recovery_hooks).push(Arc::new(hook));
    }

    fn mutate_machine(
        &self,
        mutate: impl FnOnce(&mut ConnectivityMachine, Duration) -> Vec<ConnectivityTransition>,
    ) -> Vec<ConnectivityTransition> {
        let now = self.clock.now();
        let (transitions, wakers) = {
            let mut shared = lock_unpoisoned(&self.shared);
            let transitions = mutate(&mut shared.machine, now);
            let wakers = if transitions.is_empty() {
                Vec::new()
            } else {
                shared.version = shared.version.saturating_add(transitions.len() as u64);
                std::mem::take(&mut shared.wakers)
                    .into_iter()
                    .map(|(_, waker)| waker)
                    .collect()
            };
            (transitions, wakers)
        };

        for waker in wakers {
            waker.wake();
        }

        if transitions
            .iter()
            .any(|transition| transition.recovered_from_unreachable)
        {
            let hooks = lock_unpoisoned(&self.recovery_hooks).clone();
            for transition in transitions
                .iter()
                .filter(|transition| transition.recovered_from_unreachable)
            {
                for hook in &hooks {
                    hook(*transition);
                }
            }
        }

        transitions
    }

    fn record_operation_outcome(
        &self,
        outcome: ConnectivityOutcome,
    ) -> Vec<ConnectivityTransition> {
        self.mutate_machine(|machine, now| machine.record_outcome_at(outcome, now))
    }

    fn record_probe_outcome(&self, outcome: ConnectivityOutcome) -> Vec<ConnectivityTransition> {
        self.mutate_machine(|machine, now| machine.record_probe_result_at(outcome, now))
    }

    fn note_read_result<T>(&self, result: &Result<T, DataError>, acts_as_probe: bool) {
        let outcome = ConnectivityOutcome::from_data_result(result);
        if self.uses_observed_refetches() && acts_as_probe {
            self.record_probe_outcome(outcome);
        } else {
            self.record_operation_outcome(outcome);
        }
    }

    fn note_mutation_result<T, R: Resource>(&self, result: &Result<T, MutationError<R>>) {
        self.record_operation_outcome(ConnectivityOutcome::from_mutation_result(result));
    }

    fn note_bulk_mutation_result<T, R: Resource>(
        &self,
        result: &Result<BulkResult<R, T>, MutationError<R>>,
    ) {
        self.record_operation_outcome(ConnectivityOutcome::from_bulk_mutation_result(result));
    }

    fn note_probe_dispatch(&self) -> bool {
        let mut accepted = false;
        self.mutate_machine(|machine, now| {
            let transitions: Vec<_> = machine.advance_to(now).into_iter().collect();
            accepted = machine.record_probe_dispatch();
            transitions
        });
        accepted
    }
}

impl<P> ProviderGateway<P>
where
    P: DataProvider + ConnectivityProbe,
{
    /// Runs one direct connectivity probe and feeds its taxonomy outcome to
    /// the machine.
    ///
    /// The probe schedule remains caller-driven: use [`Self::probe_due`] or
    /// [`Self::next_probe_due`] when implementing automatic probing. Calling
    /// this method explicitly is valid even between scheduled attempts because
    /// a probe is an idempotent read.
    pub async fn probe(&self) -> Result<Duration, DataError> {
        self.observed_refetch_probe.store(false, Ordering::Release);
        let tracked_probe = self.note_probe_dispatch();
        let mut cancellation = ProbeCancellationGuard::new(self, tracked_probe);
        let result = self.provider.ping().await;
        cancellation.disarm();
        let outcome = ConnectivityOutcome::from_data_result(&result);
        if tracked_probe {
            self.record_probe_outcome(outcome);
        } else {
            self.record_operation_outcome(outcome);
        }
        result
    }
}

struct ProbeCancellationGuard<'a, P: DataProvider> {
    gateway: Option<&'a ProviderGateway<P>>,
    tracked_probe: bool,
}

impl<'a, P: DataProvider> ProbeCancellationGuard<'a, P> {
    fn new(gateway: &'a ProviderGateway<P>, tracked_probe: bool) -> Self {
        Self {
            gateway: Some(gateway),
            tracked_probe,
        }
    }

    fn disarm(&mut self) {
        self.gateway = None;
    }
}

impl<P: DataProvider> Drop for ProbeCancellationGuard<'_, P> {
    fn drop(&mut self) {
        if let Some(gateway) = self.gateway.take() {
            if self.tracked_probe {
                gateway.record_probe_outcome(ConnectivityOutcome::cancellation());
            } else {
                gateway.record_operation_outcome(ConnectivityOutcome::cancellation());
            }
        }
    }
}

impl<P: DataProvider> DataProvider for ProviderGateway<P> {
    fn capabilities(&self) -> Capabilities {
        self.provider.capabilities()
    }

    fn get_list<R: Resource>(
        &self,
        params: GetListParams<R>,
    ) -> impl Future<Output = Result<GetListResult<R>, DataError>> + Send {
        let inner = self.provider.get_list::<R>(params);
        async move {
            let acts_as_probe = self.uses_observed_refetches()
                && !matches!(self.state(), ConnectivityState::Healthy);
            let result = inner.await;
            self.note_read_result(&result, acts_as_probe);
            result
        }
    }

    fn get_one<R: Resource>(
        &self,
        id: R::Id,
    ) -> impl Future<Output = Result<R::Record, DataError>> + Send {
        let inner = self.provider.get_one::<R>(id);
        async move {
            let result = inner.await;
            self.note_read_result(&result, false);
            result
        }
    }

    fn get_many<R: Resource>(
        &self,
        ids: &[R::Id],
    ) -> impl Future<Output = Result<Vec<R::Record>, DataError>> + Send {
        let inner = self.provider.get_many::<R>(ids);
        async move {
            let result = inner.await;
            self.note_read_result(&result, false);
            result
        }
    }

    async fn create<R: Resource>(
        &self,
        payload: &R::CreatePayload,
    ) -> Result<R::Record, MutationError<R>> {
        if matches!(self.state(), ConnectivityState::Unreachable) {
            return Err(unreachable_mutation());
        }
        let result = self.provider.create(payload).await;
        self.note_mutation_result(&result);
        result
    }

    async fn update<R: Resource>(
        &self,
        id: R::Id,
        patch: &UpdatePatch<R>,
        previous: &R::Record,
    ) -> Result<R::Record, MutationError<R>> {
        if matches!(self.state(), ConnectivityState::Unreachable) {
            return Err(unreachable_mutation());
        }
        let result = self.provider.update(id, patch, previous).await;
        self.note_mutation_result(&result);
        result
    }

    async fn delete<R: Resource>(
        &self,
        id: R::Id,
        previous: &R::Record,
    ) -> Result<(), MutationError<R>> {
        if matches!(self.state(), ConnectivityState::Unreachable) {
            return Err(unreachable_mutation());
        }
        let result = self.provider.delete(id, previous).await;
        self.note_mutation_result(&result);
        result
    }

    async fn create_many<R: Resource>(
        &self,
        payloads: &[R::CreatePayload],
    ) -> Result<BulkResult<R, R::Record>, MutationError<R>> {
        if matches!(self.state(), ConnectivityState::Unreachable) {
            return Err(unreachable_mutation());
        }
        let result = self.provider.create_many(payloads).await;
        self.note_bulk_mutation_result(&result);
        result
    }

    async fn update_many<R: Resource>(
        &self,
        ids: &[R::Id],
        patch: &UpdatePatch<R>,
    ) -> Result<BulkResult<R, ()>, MutationError<R>> {
        if matches!(self.state(), ConnectivityState::Unreachable) {
            return Err(unreachable_mutation());
        }
        let result = self.provider.update_many(ids, patch).await;
        self.note_bulk_mutation_result(&result);
        result
    }

    async fn delete_many<R: Resource>(
        &self,
        ids: &[R::Id],
    ) -> Result<BulkResult<R, ()>, MutationError<R>> {
        if matches!(self.state(), ConnectivityState::Unreachable) {
            return Err(unreachable_mutation());
        }
        let result = self.provider.delete_many(ids).await;
        self.note_bulk_mutation_result(&result);
        result
    }
}

impl<P: DataProvider> fmt::Debug for ProviderGateway<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderGateway")
            .field("state", &lock_unpoisoned(&self.shared).machine.state())
            .field(
                "recovery_epoch",
                &lock_unpoisoned(&self.shared).machine.recovery_epoch(),
            )
            .field("uses_observed_refetches", &self.uses_observed_refetches())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::error::Error as _;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use super::*;
    use crate::mutation::{FullSettlement, MutationCoordinator, Settlement};
    use crate::provider::test_support::block_on;
    use crate::provider::{
        FieldIdent, FilterOp, FilterValue, PaginationMode, Query, UpdatePatch, Window,
        test_support::poll_once,
    };
    use crate::replica::{
        FreshnessTracker, QueryKey, Replica, mark_stale_on_connectivity_recovery,
    };

    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct Account {
        id: u64,
        name: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum AccountField {
        Id,
        Name,
    }

    impl FieldIdent for AccountField {
        const COUNT: usize = 2;

        fn index(self) -> usize {
            self as usize
        }

        fn name(self) -> &'static str {
            match self {
                Self::Id => "id",
                Self::Name => "name",
            }
        }
    }

    struct Accounts;

    impl Resource for Accounts {
        const KEY: &'static str = "accounts";
        type Record = Account;
        type Id = u64;
        type Field = AccountField;
        type CreatePayload = String;
    }

    fn account(id: u64, name: &str) -> Account {
        Account {
            id,
            name: name.to_owned(),
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum DataScript {
        Success,
        RetryableTransport,
        NonRetryableTransport,
        Unauthenticated,
        Forbidden,
        NotFound,
        UnsupportedQuery,
        ProviderFailure,
    }

    impl DataScript {
        fn error(self) -> Option<DataError> {
            match self {
                Self::Success => None,
                Self::RetryableTransport => {
                    Some(DataError::transport(true, "scripted retryable transport"))
                }
                Self::NonRetryableTransport => Some(DataError::transport(
                    false,
                    "scripted non-retryable transport",
                )),
                Self::Unauthenticated => Some(DataError::Unauthenticated),
                Self::Forbidden => Some(DataError::Forbidden),
                Self::NotFound => Some(DataError::NotFound),
                Self::UnsupportedQuery => Some(DataError::unsupported("scripted query")),
                Self::ProviderFailure => Some(DataError::provider("scripted provider")),
            }
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum MutationScript {
        Success,
        Data(DataScript),
        Validation,
        Conflict,
        PartialRetryableBulk,
    }

    impl MutationScript {
        fn result<T, R: Resource>(self, value: T) -> Result<T, MutationError<R>> {
            match self {
                Self::Success => Ok(value),
                Self::Data(script) => Err(MutationError::Data(
                    script.error().expect("non-success data script"),
                )),
                Self::Validation => Err(MutationError::Validation(Vec::new())),
                Self::Conflict => Err(MutationError::Conflict),
                Self::PartialRetryableBulk => unreachable!("bulk-only script"),
            }
        }

        fn bulk_result<T, R: Resource>(self) -> Result<BulkResult<R, T>, MutationError<R>> {
            if matches!(self, Self::PartialRetryableBulk) {
                let mut bulk = BulkResult::new();
                bulk.errors.push((
                    0,
                    MutationError::Data(DataError::transport(true, "scripted item transport")),
                ));
                return Ok(bulk);
            }
            self.result(BulkResult::new())
        }
    }

    struct ScriptedProvider {
        rows: Vec<Account>,
        read_script: Mutex<VecDeque<DataScript>>,
        write_script: Mutex<VecDeque<MutationScript>>,
        read_calls: AtomicUsize,
        write_calls: AtomicUsize,
    }

    impl ScriptedProvider {
        fn new(rows: Vec<Account>) -> Self {
            Self {
                rows,
                read_script: Mutex::new(VecDeque::new()),
                write_script: Mutex::new(VecDeque::new()),
                read_calls: AtomicUsize::new(0),
                write_calls: AtomicUsize::new(0),
            }
        }

        fn push_reads(&self, scripts: impl IntoIterator<Item = DataScript>) {
            lock_unpoisoned(&self.read_script).extend(scripts);
        }

        fn push_writes(&self, scripts: impl IntoIterator<Item = MutationScript>) {
            lock_unpoisoned(&self.write_script).extend(scripts);
        }

        fn next_read(&self) -> DataScript {
            lock_unpoisoned(&self.read_script)
                .pop_front()
                .unwrap_or(DataScript::Success)
        }

        fn next_write(&self) -> MutationScript {
            lock_unpoisoned(&self.write_script)
                .pop_front()
                .unwrap_or(MutationScript::Success)
        }

        fn read_calls(&self) -> usize {
            self.read_calls.load(Ordering::SeqCst)
        }

        fn write_calls(&self) -> usize {
            self.write_calls.load(Ordering::SeqCst)
        }
    }

    fn convert_record<T, U>(value: &T) -> U
    where
        T: serde::Serialize,
        U: serde::de::DeserializeOwned,
    {
        serde_json::from_value(serde_json::to_value(value).expect("serialize"))
            .expect("deserialize")
    }

    impl DataProvider for ScriptedProvider {
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                pagination: PaginationMode::RandomAccess,
                counting: true,
                ..Capabilities::minimal()
            }
        }

        fn get_list<R: Resource>(
            &self,
            params: GetListParams<R>,
        ) -> impl Future<Output = Result<GetListResult<R>, DataError>> + Send {
            self.read_calls.fetch_add(1, Ordering::SeqCst);
            let script = self.next_read();
            let result = if let Some(error) = script.error() {
                Err(error)
            } else {
                let slice: Vec<Account> = match params.window {
                    Window::Range { offset, len } => {
                        self.rows.iter().skip(offset).take(len).cloned().collect()
                    }
                    Window::Cursor { len, .. } => self.rows.iter().take(len).cloned().collect(),
                };
                let items = slice.iter().map(convert_record).collect();
                Ok(GetListResult {
                    items,
                    total: Some(self.rows.len()),
                    next: None,
                    drifted: Vec::new(),
                })
            };
            std::future::ready(result)
        }

        fn get_one<R: Resource>(
            &self,
            id: R::Id,
        ) -> impl Future<Output = Result<R::Record, DataError>> + Send {
            self.read_calls.fetch_add(1, Ordering::SeqCst);
            let script = self.next_read();
            let result = if let Some(error) = script.error() {
                Err(error)
            } else {
                let wanted: u64 = convert_record(&id);
                self.rows
                    .iter()
                    .find(|row| row.id == wanted)
                    .map(convert_record)
                    .ok_or(DataError::NotFound)
            };
            std::future::ready(result)
        }

        fn get_many<R: Resource>(
            &self,
            ids: &[R::Id],
        ) -> impl Future<Output = Result<Vec<R::Record>, DataError>> + Send {
            self.read_calls.fetch_add(1, Ordering::SeqCst);
            let script = self.next_read();
            let result = if let Some(error) = script.error() {
                Err(error)
            } else {
                let wanted: Vec<u64> = ids.iter().map(convert_record).collect();
                Ok(self
                    .rows
                    .iter()
                    .filter(|row| wanted.contains(&row.id))
                    .map(convert_record)
                    .collect())
            };
            std::future::ready(result)
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn create<R: Resource>(
            &self,
            _payload: &R::CreatePayload,
        ) -> Result<R::Record, MutationError<R>> {
            self.write_calls.fetch_add(1, Ordering::SeqCst);
            let script = self.next_write();
            let created = account(100, "created");
            script.result(convert_record(&created))
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn update<R: Resource>(
            &self,
            _id: R::Id,
            _patch: &UpdatePatch<R>,
            previous: &R::Record,
        ) -> Result<R::Record, MutationError<R>> {
            self.write_calls.fetch_add(1, Ordering::SeqCst);
            self.next_write().result(previous.clone())
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn delete<R: Resource>(
            &self,
            _id: R::Id,
            _previous: &R::Record,
        ) -> Result<(), MutationError<R>> {
            self.write_calls.fetch_add(1, Ordering::SeqCst);
            self.next_write().result(())
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn create_many<R: Resource>(
            &self,
            _payloads: &[R::CreatePayload],
        ) -> Result<BulkResult<R, R::Record>, MutationError<R>> {
            self.write_calls.fetch_add(1, Ordering::SeqCst);
            self.next_write().bulk_result()
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn update_many<R: Resource>(
            &self,
            _ids: &[R::Id],
            _patch: &UpdatePatch<R>,
        ) -> Result<BulkResult<R, ()>, MutationError<R>> {
            self.write_calls.fetch_add(1, Ordering::SeqCst);
            self.next_write().bulk_result()
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn delete_many<R: Resource>(
            &self,
            _ids: &[R::Id],
        ) -> Result<BulkResult<R, ()>, MutationError<R>> {
            self.write_calls.fetch_add(1, Ordering::SeqCst);
            self.next_write().bulk_result()
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum PingScript {
        Complete(DataScript),
        Pending,
    }

    struct ProbingProvider<P> {
        inner: P,
        ping_script: Mutex<VecDeque<PingScript>>,
        ping_calls: AtomicUsize,
    }

    impl<P> ProbingProvider<P> {
        fn new(inner: P) -> Self {
            Self {
                inner,
                ping_script: Mutex::new(VecDeque::new()),
                ping_calls: AtomicUsize::new(0),
            }
        }

        fn push_pings(&self, scripts: impl IntoIterator<Item = DataScript>) {
            lock_unpoisoned(&self.ping_script)
                .extend(scripts.into_iter().map(PingScript::Complete));
        }

        fn push_pending_ping(&self) {
            lock_unpoisoned(&self.ping_script).push_back(PingScript::Pending);
        }

        fn ping_calls(&self) -> usize {
            self.ping_calls.load(Ordering::SeqCst)
        }
    }

    impl<P: DataProvider> DataProvider for ProbingProvider<P> {
        fn capabilities(&self) -> Capabilities {
            self.inner.capabilities()
        }

        fn get_list<R: Resource>(
            &self,
            params: GetListParams<R>,
        ) -> impl Future<Output = Result<GetListResult<R>, DataError>> + Send {
            self.inner.get_list::<R>(params)
        }

        fn get_one<R: Resource>(
            &self,
            id: R::Id,
        ) -> impl Future<Output = Result<R::Record, DataError>> + Send {
            self.inner.get_one::<R>(id)
        }

        fn get_many<R: Resource>(
            &self,
            ids: &[R::Id],
        ) -> impl Future<Output = Result<Vec<R::Record>, DataError>> + Send {
            self.inner.get_many::<R>(ids)
        }

        fn create<R: Resource>(
            &self,
            payload: &R::CreatePayload,
        ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send {
            self.inner.create::<R>(payload)
        }

        fn update<R: Resource>(
            &self,
            id: R::Id,
            patch: &UpdatePatch<R>,
            previous: &R::Record,
        ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send {
            self.inner.update::<R>(id, patch, previous)
        }

        fn delete<R: Resource>(
            &self,
            id: R::Id,
            previous: &R::Record,
        ) -> impl Future<Output = Result<(), MutationError<R>>> + Send {
            self.inner.delete::<R>(id, previous)
        }

        fn create_many<R: Resource>(
            &self,
            payloads: &[R::CreatePayload],
        ) -> impl Future<Output = Result<BulkResult<R, R::Record>, MutationError<R>>> + Send
        {
            self.inner.create_many::<R>(payloads)
        }

        fn update_many<R: Resource>(
            &self,
            ids: &[R::Id],
            patch: &UpdatePatch<R>,
        ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send {
            self.inner.update_many::<R>(ids, patch)
        }

        fn delete_many<R: Resource>(
            &self,
            ids: &[R::Id],
        ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send {
            self.inner.delete_many::<R>(ids)
        }
    }

    impl<P: DataProvider> ConnectivityProbe for ProbingProvider<P> {
        async fn ping(&self) -> Result<Duration, DataError> {
            self.ping_calls.fetch_add(1, Ordering::SeqCst);
            let script = lock_unpoisoned(&self.ping_script)
                .pop_front()
                .unwrap_or(PingScript::Complete(DataScript::Success));
            match script {
                PingScript::Pending => std::future::pending::<Result<Duration, DataError>>().await,
                PingScript::Complete(script) => match script.error() {
                    Some(error) => Err(error),
                    None => Ok(Duration::from_millis(2)),
                },
            }
        }
    }

    fn manual_clock() -> (Arc<ManualConnectivityClock>, Arc<dyn ConnectivityClock>) {
        let manual = Arc::new(ManualConnectivityClock::new());
        let clock: Arc<dyn ConnectivityClock> = manual.clone();
        (manual, clock)
    }

    fn list_params() -> GetListParams<Accounts> {
        GetListParams {
            query: Query::new().filter(AccountField::Id, FilterOp::Eq, FilterValue::I64(1)),
            window: Window::Range { offset: 0, len: 10 },
        }
    }

    #[test]
    fn config_defaults_match_the_pinned_thresholds() {
        let config = ConnectivityConfig::default();
        assert_eq!(config.degraded_failure_threshold, 3);
        assert_eq!(config.degraded_timeout, Duration::from_secs(15));
        assert_eq!(config.probe_initial_backoff, Duration::from_secs(1));
        assert_eq!(config.probe_max_backoff, Duration::from_secs(30));

        let machine = ConnectivityMachine::default();
        assert_eq!(machine.state(), ConnectivityState::Healthy);
        assert_eq!(machine.recovery_epoch(), 0);
    }

    #[test]
    fn outcome_classification_uses_only_the_error_taxonomy() {
        let success: Result<(), DataError> = Ok(());
        assert_eq!(
            ConnectivityOutcome::from_data_result(&success),
            ConnectivityOutcome::Success
        );

        let retryable: Result<(), DataError> = Err(DataError::transport(true, "reset"));
        assert_eq!(
            ConnectivityOutcome::from_data_result(&retryable),
            ConnectivityOutcome::RetryableTransport
        );
        let non_retryable: Result<(), DataError> = Err(DataError::transport(false, "tls"));
        assert_eq!(
            ConnectivityOutcome::from_data_result(&non_retryable),
            ConnectivityOutcome::NonRetryableTransport
        );

        for error in [
            DataError::Unauthenticated,
            DataError::Forbidden,
            DataError::NotFound,
            DataError::unsupported("operator"),
            DataError::provider("boom"),
        ] {
            let result: Result<(), DataError> = Err(error);
            assert_eq!(
                ConnectivityOutcome::from_data_result(&result),
                ConnectivityOutcome::Unaffected
            );
        }

        let mutation_success: Result<(), MutationError<Accounts>> = Ok(());
        assert_eq!(
            ConnectivityOutcome::from_mutation_result(&mutation_success),
            ConnectivityOutcome::Success
        );
        let mutation_retryable: Result<(), MutationError<Accounts>> =
            Err(MutationError::Data(DataError::transport(true, "reset")));
        assert_eq!(
            ConnectivityOutcome::from_mutation_result(&mutation_retryable),
            ConnectivityOutcome::RetryableTransport
        );
        let mutation_validation: Result<(), MutationError<Accounts>> = Err(
            MutationError::Validation(vec![(AccountField::Name, "required".to_owned())]),
        );
        assert_eq!(
            ConnectivityOutcome::from_mutation_result(&mutation_validation),
            ConnectivityOutcome::Unaffected
        );
        let mutation_conflict: Result<(), MutationError<Accounts>> = Err(MutationError::Conflict);
        assert_eq!(
            ConnectivityOutcome::from_mutation_result(&mutation_conflict),
            ConnectivityOutcome::Unaffected
        );

        let mut partial_retryable = BulkResult::<Accounts, Account>::new();
        partial_retryable.ok.push((0, account(1, "Ada")));
        partial_retryable
            .errors
            .push((1, MutationError::Data(DataError::transport(true, "reset"))));
        assert_eq!(
            ConnectivityOutcome::from_bulk_mutation_result(&Ok(partial_retryable)),
            ConnectivityOutcome::RetryableTransport,
            "loop-fallback bulk writes must still feed per-item transport failures"
        );

        let mut mixed_transport = BulkResult::<Accounts, ()>::new();
        mixed_transport
            .errors
            .push((0, MutationError::Data(DataError::transport(true, "reset"))));
        mixed_transport
            .errors
            .push((1, MutationError::Data(DataError::transport(false, "tls"))));
        assert_eq!(
            ConnectivityOutcome::from_bulk_mutation_result(&Ok(mixed_transport)),
            ConnectivityOutcome::NonRetryableTransport
        );

        let mut validation_only = BulkResult::<Accounts, ()>::new();
        validation_only.errors.push((
            0,
            MutationError::Validation(vec![(AccountField::Name, "required".to_owned())]),
        ));
        assert_eq!(
            ConnectivityOutcome::from_bulk_mutation_result(&Ok(validation_only)),
            ConnectivityOutcome::Unaffected
        );
        assert_eq!(
            ConnectivityOutcome::from_bulk_mutation_result(&Ok(BulkResult::<Accounts, ()>::new())),
            ConnectivityOutcome::Success
        );
        assert_eq!(
            ConnectivityOutcome::cancellation(),
            ConnectivityOutcome::Cancelled
        );
    }

    #[test]
    fn healthy_retryable_transport_failure_moves_to_degraded() {
        let mut machine = ConnectivityMachine::default();
        let transition = machine
            .record_outcome(ConnectivityOutcome::RetryableTransport)
            .expect("transition");
        assert_eq!(transition.from, ConnectivityState::Healthy);
        assert_eq!(transition.to, ConnectivityState::Degraded);
        assert!(!transition.recovered_from_unreachable);
        assert_eq!(machine.state(), ConnectivityState::Degraded);
        assert_eq!(machine.consecutive_transport_failures(), 1);
        assert_eq!(machine.degraded_since(), Some(Duration::ZERO));
        assert_eq!(machine.next_probe_due(), Some(Duration::from_secs(1)));
    }

    #[test]
    fn non_retryable_transport_failure_moves_healthy_or_degraded_to_unreachable() {
        let mut healthy = ConnectivityMachine::default();
        let direct = healthy
            .record_outcome(ConnectivityOutcome::NonRetryableTransport)
            .expect("direct transition");
        assert_eq!(direct.from, ConnectivityState::Healthy);
        assert_eq!(direct.to, ConnectivityState::Unreachable);
        assert_eq!(healthy.state(), ConnectivityState::Unreachable);

        let mut degraded = ConnectivityMachine::default();
        degraded.record_outcome(ConnectivityOutcome::RetryableTransport);
        let fatal = degraded
            .record_outcome(ConnectivityOutcome::NonRetryableTransport)
            .expect("fatal transition");
        assert_eq!(fatal.from, ConnectivityState::Degraded);
        assert_eq!(fatal.to, ConnectivityState::Unreachable);
        assert_eq!(degraded.state(), ConnectivityState::Unreachable);
    }

    #[test]
    fn three_consecutive_transport_failures_move_degraded_to_unreachable() {
        let mut machine = ConnectivityMachine::default();
        machine.record_outcome(ConnectivityOutcome::RetryableTransport);
        assert_eq!(machine.state(), ConnectivityState::Degraded);

        assert!(
            machine
                .record_outcome(ConnectivityOutcome::RetryableTransport)
                .is_none()
        );
        assert_eq!(machine.consecutive_transport_failures(), 2);
        assert_eq!(machine.state(), ConnectivityState::Degraded);

        let third = machine
            .record_outcome(ConnectivityOutcome::RetryableTransport)
            .expect("third failure transition");
        assert_eq!(third.from, ConnectivityState::Degraded);
        assert_eq!(third.to, ConnectivityState::Unreachable);
        assert_eq!(machine.consecutive_transport_failures(), 3);
        assert_eq!(machine.state(), ConnectivityState::Unreachable);
    }

    #[test]
    fn degraded_timeout_uses_the_injected_logical_clock() {
        let mut machine = ConnectivityMachine::default();
        machine.record_outcome_at(
            ConnectivityOutcome::RetryableTransport,
            Duration::from_secs(10),
        );
        assert_eq!(machine.degraded_since(), Some(Duration::from_secs(10)));

        assert!(machine.advance_to(Duration::from_millis(24_999)).is_none());
        assert_eq!(machine.state(), ConnectivityState::Degraded);

        let timeout = machine
            .advance_to(Duration::from_secs(25))
            .expect("timeout transition");
        assert_eq!(timeout.from, ConnectivityState::Degraded);
        assert_eq!(timeout.to, ConnectivityState::Unreachable);
        assert_eq!(timeout.at, Duration::from_secs(25));
    }

    #[test]
    fn tunable_thresholds_change_failure_count_timeout_and_backoff() {
        let config = ConnectivityConfig {
            degraded_failure_threshold: 2,
            degraded_timeout: Duration::from_secs(60),
            probe_initial_backoff: Duration::from_millis(250),
            probe_max_backoff: Duration::from_secs(1),
        };
        let mut machine = ConnectivityMachine::new(config);
        machine.record_outcome(ConnectivityOutcome::RetryableTransport);
        assert_eq!(machine.next_probe_due(), Some(Duration::from_millis(250)));
        let second = machine
            .record_outcome(ConnectivityOutcome::RetryableTransport)
            .expect("threshold transition");
        assert_eq!(second.to, ConnectivityState::Unreachable);
        assert!(
            machine.advance(Duration::from_secs(30)).is_none(),
            "the custom 60 second timeout must not use the 15 second default"
        );
    }

    #[test]
    fn degraded_success_returns_to_healthy_without_recovery_flag() {
        let mut machine = ConnectivityMachine::default();
        machine.record_outcome(ConnectivityOutcome::RetryableTransport);
        let transition = machine
            .record_outcome(ConnectivityOutcome::Success)
            .expect("healing transition");
        assert_eq!(transition.from, ConnectivityState::Degraded);
        assert_eq!(transition.to, ConnectivityState::Healthy);
        assert!(!transition.recovered_from_unreachable);
        assert_eq!(machine.state(), ConnectivityState::Healthy);
        assert_eq!(machine.recovery_epoch(), 0);
        assert_eq!(machine.consecutive_transport_failures(), 0);
        assert_eq!(machine.next_probe_due(), None);
    }

    #[test]
    fn unreachable_success_recovers_and_sets_the_staleness_recovery_flag() {
        let mut machine = ConnectivityMachine::default();
        machine.record_outcome(ConnectivityOutcome::NonRetryableTransport);
        assert_eq!(machine.state(), ConnectivityState::Unreachable);

        let recovery = machine
            .record_outcome(ConnectivityOutcome::Success)
            .expect("recovery transition");
        assert_eq!(recovery.from, ConnectivityState::Unreachable);
        assert_eq!(recovery.to, ConnectivityState::Healthy);
        assert!(recovery.recovered_from_unreachable);
        assert_eq!(machine.recovery_epoch(), 1);
        assert_eq!(machine.next_probe_due(), None);
    }

    #[test]
    fn unaffected_outcomes_leave_state_counter_and_degraded_timer_unchanged() {
        let unauthenticated: Result<(), DataError> = Err(DataError::Unauthenticated);
        let forbidden: Result<(), DataError> = Err(DataError::Forbidden);
        let not_found: Result<(), DataError> = Err(DataError::NotFound);
        let unsupported: Result<(), DataError> = Err(DataError::unsupported("operator"));
        let provider: Result<(), DataError> = Err(DataError::provider("boom"));
        let validation: Result<(), MutationError<Accounts>> =
            Err(MutationError::Validation(vec![(
                AccountField::Name,
                "required".to_owned(),
            )]));
        let conflict: Result<(), MutationError<Accounts>> = Err(MutationError::Conflict);
        let outcomes = [
            ConnectivityOutcome::from_data_result(&unauthenticated),
            ConnectivityOutcome::from_data_result(&forbidden),
            ConnectivityOutcome::from_data_result(&not_found),
            ConnectivityOutcome::from_data_result(&unsupported),
            ConnectivityOutcome::from_data_result(&provider),
            ConnectivityOutcome::from_mutation_result(&validation),
            ConnectivityOutcome::from_mutation_result(&conflict),
            ConnectivityOutcome::cancellation(),
            ConnectivityOutcome::unaffected(),
        ];

        for outcome in outcomes {
            let mut machine = ConnectivityMachine::default();
            machine.record_outcome(ConnectivityOutcome::RetryableTransport);
            let started = machine.degraded_since();
            machine.record_outcome_at(outcome, Duration::from_secs(5));

            assert_eq!(machine.state(), ConnectivityState::Degraded);
            assert_eq!(machine.consecutive_transport_failures(), 1);
            assert_eq!(machine.degraded_since(), started);
            assert!(
                machine.advance_to(Duration::from_millis(14_999)).is_none(),
                "unaffected outcome {outcome:?} must not restart the timer"
            );
            assert!(
                machine.advance_to(Duration::from_secs(15)).is_some(),
                "unaffected outcome {outcome:?} must not clear the timer"
            );
        }
    }

    #[test]
    fn timeout_before_late_success_emits_unreachable_then_recovery() {
        let mut machine = ConnectivityMachine::default();
        machine.record_outcome(ConnectivityOutcome::RetryableTransport);
        let transitions =
            machine.record_outcome_at(ConnectivityOutcome::Success, Duration::from_secs(15));
        assert_eq!(transitions.len(), 2);
        assert_eq!(transitions[0].from, ConnectivityState::Degraded);
        assert_eq!(transitions[0].to, ConnectivityState::Unreachable);
        assert_eq!(transitions[1].from, ConnectivityState::Unreachable);
        assert_eq!(transitions[1].to, ConnectivityState::Healthy);
        assert!(transitions[1].recovered_from_unreachable);
        assert_eq!(machine.recovery_epoch(), 1);
    }

    #[test]
    fn probe_backoff_doubles_to_the_cap_and_resets_on_healthy() {
        let mut machine = ConnectivityMachine::default();
        machine.record_outcome(ConnectivityOutcome::RetryableTransport);
        let expected = [1_u64, 2, 4, 8, 16, 30, 30];
        let mut elapsed = 0_u64;

        for delay in expected {
            let due = Duration::from_secs(elapsed + delay);
            assert_eq!(machine.next_probe_due(), Some(due));
            machine.advance_to(due);
            assert!(machine.probe_due());
            assert!(machine.record_probe_dispatch());
            machine.record_probe_result(ConnectivityOutcome::RetryableTransport);
            elapsed += delay;
        }

        machine.record_outcome(ConnectivityOutcome::Success);
        assert_eq!(machine.state(), ConnectivityState::Healthy);
        assert_eq!(machine.next_probe_due(), None);

        machine.record_outcome_at(
            ConnectivityOutcome::RetryableTransport,
            Duration::from_secs(200),
        );
        assert_eq!(
            machine.next_probe_due(),
            Some(Duration::from_secs(201)),
            "returning to Healthy resets the backoff to the initial delay"
        );
    }

    #[test]
    fn probe_failure_that_enters_degraded_does_not_consume_the_first_recovery_backoff() {
        let mut machine = ConnectivityMachine::default();
        machine.record_probe_result(ConnectivityOutcome::RetryableTransport);
        assert_eq!(machine.state(), ConnectivityState::Degraded);
        assert_eq!(machine.next_probe_due(), Some(Duration::from_secs(1)));

        machine.advance_to(Duration::from_secs(1));
        assert!(machine.record_probe_dispatch());
        machine.record_probe_result(ConnectivityOutcome::RetryableTransport);
        assert_eq!(
            machine.next_probe_due(),
            Some(Duration::from_secs(3)),
            "the first scheduled recovery probe is still one second after degradation, then two seconds after that"
        );
    }

    #[test]
    fn early_untracked_observed_refetch_consumes_the_current_probe_interval() {
        let mut machine = ConnectivityMachine::default();
        machine.record_outcome(ConnectivityOutcome::RetryableTransport);
        assert_eq!(machine.next_probe_due(), Some(Duration::from_secs(1)));

        machine.record_probe_result_at(
            ConnectivityOutcome::RetryableTransport,
            Duration::from_millis(500),
        );
        assert_eq!(
            machine.next_probe_due(),
            Some(Duration::from_millis(2_500)),
            "an early observed refetch is the first probe, so its failure is followed by the two second backoff"
        );

        machine.record_probe_result_at(
            ConnectivityOutcome::RetryableTransport,
            Duration::from_millis(2_500),
        );
        assert_eq!(
            machine.next_probe_due(),
            Some(Duration::from_millis(6_500)),
            "consuming the first interval must not break the following four second backoff"
        );
    }

    #[test]
    fn untracked_probe_failure_that_moves_to_unreachable_keeps_the_doubled_backoff() {
        let mut machine = ConnectivityMachine::default();
        machine.record_outcome(ConnectivityOutcome::RetryableTransport);
        machine.advance_to(Duration::from_secs(1));

        let fatal = machine
            .record_probe_result(ConnectivityOutcome::NonRetryableTransport)
            .expect("non-retryable probe failure transition");
        assert_eq!(fatal.from, ConnectivityState::Degraded);
        assert_eq!(fatal.to, ConnectivityState::Unreachable);
        assert_eq!(
            machine.next_probe_due(),
            Some(Duration::from_secs(3)),
            "the Degraded -> Unreachable transition must not restart or duplicate the initial one second backoff"
        );
    }

    fn gateway_with_manual_clock<P: DataProvider>(
        provider: P,
    ) -> (Arc<ManualConnectivityClock>, ProviderGateway<P>) {
        let (manual, clock) = manual_clock();
        let gateway = ProviderGateway::with_clock(provider, clock);
        (manual, gateway)
    }

    fn seeded_replica() -> (Replica<Accounts>, QueryKey<Accounts>, Account) {
        let mut replica = Replica::<Accounts>::new(|row| row.id);
        let key = QueryKey::from_query(&Query::<Accounts>::new());
        let original = account(1, "Ada");
        let tickets = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 1 });
        replica
            .complete_fetch(
                &tickets[0],
                Ok(GetListResult {
                    items: vec![original.clone()],
                    total: Some(1),
                    next: None,
                    drifted: Vec::new(),
                }),
            )
            .expect("seed fetch");
        (replica, key, original)
    }

    fn row_name(replica: &Replica<Accounts>, key: &QueryKey<Accounts>, row: usize) -> String {
        replica
            .entry(key)
            .expect("query entry")
            .row(row, replica.store())
            .expect("row slot")
            .expect("decodable row")
            .name
            .clone()
    }

    fn assert_unreachable_error(error: &MutationError<Accounts>) {
        let MutationError::Data(data_error) = error else {
            panic!("expected fail-fast Data error, got {error:?}");
        };
        let DataError::Transport { retryable, .. } = data_error else {
            panic!("expected transport error, got {data_error:?}");
        };
        assert!(retryable);
        let source = data_error.source().expect("fail-fast source");
        assert!(
            source
                .to_string()
                .contains("connectivity state is Unreachable"),
            "source must name the unreachable connectivity state: {source}"
        );
        assert!(
            source
                .to_string()
                .contains("without contacting the Backend"),
            "source must state that the Backend was not contacted: {source}"
        );
    }

    fn assert_unreachable_result<T>(result: &Result<T, MutationError<Accounts>>) {
        let Err(error) = result else {
            panic!("expected fail-fast write error");
        };
        assert_unreachable_error(error);
    }

    fn update_patch(name: &str) -> UpdatePatch<Accounts> {
        UpdatePatch::<Accounts>::new().with(AccountField::Name, FilterValue::Text(name.to_owned()))
    }

    #[test]
    fn subscription_completes_under_the_minimal_non_tokio_executor() {
        let provider = ScriptedProvider::new(vec![account(1, "Ada")]);
        let (_manual, gateway) = gateway_with_manual_clock(provider);
        let gateway = Arc::new(gateway);
        let mut subscription = gateway.subscribe();

        assert!(
            poll_once(subscription.changed()).is_none(),
            "subscription starts pending before any transition"
        );

        let thread_gateway = Arc::clone(&gateway);
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(5));
            thread_gateway
                .provider()
                .push_reads([DataScript::RetryableTransport]);
            block_on(async move {
                let _ = thread_gateway.get_list::<Accounts>(list_params()).await;
            });
        });

        let observed = block_on(subscription.changed());
        assert_eq!(observed, ConnectivityState::Degraded);
        assert_eq!(subscription.current(), ConnectivityState::Degraded);
        handle.join().expect("transition thread");
    }

    #[test]
    fn provider_with_connectivity_probe_is_probed_directly() {
        let scripted = ScriptedProvider::new(vec![account(1, "Ada")]);
        let probing = ProbingProvider::new(scripted);
        let (manual, clock) = manual_clock();
        let gateway = ProviderGateway::with_clock(probing, clock).with_direct_probe();
        assert!(!gateway.uses_observed_refetches());

        gateway
            .provider()
            .inner
            .push_reads([DataScript::RetryableTransport]);
        let first = block_on(gateway.get_list::<Accounts>(list_params()));
        assert!(matches!(
            first,
            Err(DataError::Transport {
                retryable: true,
                ..
            })
        ));
        assert_eq!(gateway.state(), ConnectivityState::Degraded);
        assert_eq!(gateway.next_probe_due(), Some(Duration::from_secs(1)));
        assert!(!gateway.probe_due());

        manual.advance(Duration::from_secs(1));
        assert!(gateway.probe_due());
        gateway.provider().push_pings([DataScript::Success]);
        let latency = block_on(gateway.probe()).expect("probe succeeds");
        assert_eq!(latency, Duration::from_millis(2));
        assert_eq!(gateway.provider().ping_calls(), 1);
        assert_eq!(gateway.state(), ConnectivityState::Healthy);
        assert_eq!(gateway.recovery_epoch(), 0);
    }

    #[test]
    fn cancelled_direct_probe_leaves_state_unchanged_and_clears_in_flight_probe() {
        let scripted = ScriptedProvider::new(vec![account(1, "Ada")]);
        let probing = ProbingProvider::new(scripted);
        let (manual, clock) = manual_clock();
        let gateway = ProviderGateway::with_clock(probing, clock).with_direct_probe();

        gateway
            .provider()
            .inner
            .push_reads([DataScript::RetryableTransport]);
        let first = block_on(gateway.get_list::<Accounts>(list_params()));
        assert!(first.is_err());
        assert_eq!(gateway.state(), ConnectivityState::Degraded);

        gateway.provider().push_pending_ping();
        manual.advance_to(Duration::from_secs(1));
        assert!(
            poll_once(gateway.probe()).is_none(),
            "the scripted ping stays pending so dropping the polled future is a cancellation"
        );
        assert_eq!(gateway.provider().ping_calls(), 1);
        assert_eq!(
            gateway.state(),
            ConnectivityState::Degraded,
            "deliberate cancellation must not change connectivity state"
        );
        assert_eq!(
            gateway.next_probe_due(),
            Some(Duration::from_secs(3)),
            "the cancellation clears the in-flight probe instead of stalling recovery"
        );

        gateway.provider().push_pings([DataScript::Success]);
        manual.advance_to(Duration::from_secs(3));
        assert!(block_on(gateway.probe()).is_ok());
        assert_eq!(gateway.state(), ConnectivityState::Healthy);
        assert_eq!(gateway.provider().ping_calls(), 2);
    }

    #[test]
    fn direct_probe_failures_advance_backoff_and_count_toward_unreachable() {
        let scripted = ScriptedProvider::new(vec![account(1, "Ada")]);
        let probing = ProbingProvider::new(scripted);
        let (manual, clock) = manual_clock();
        let gateway = ProviderGateway::with_clock(probing, clock).with_direct_probe();

        gateway
            .provider()
            .inner
            .push_reads([DataScript::RetryableTransport]);
        let first = block_on(gateway.get_list::<Accounts>(list_params()));
        assert!(first.is_err());
        assert_eq!(gateway.state(), ConnectivityState::Degraded);
        assert_eq!(gateway.next_probe_due(), Some(Duration::from_secs(1)));

        gateway.provider().push_pings([
            DataScript::RetryableTransport,
            DataScript::RetryableTransport,
            DataScript::Success,
        ]);

        manual.advance_to(Duration::from_secs(1));
        let first_probe = block_on(gateway.probe());
        assert!(matches!(
            first_probe,
            Err(DataError::Transport {
                retryable: true,
                ..
            })
        ));
        assert_eq!(gateway.state(), ConnectivityState::Degraded);
        assert_eq!(gateway.next_probe_due(), Some(Duration::from_secs(3)));

        manual.advance_to(Duration::from_secs(3));
        let second_probe = block_on(gateway.probe());
        assert!(matches!(
            second_probe,
            Err(DataError::Transport {
                retryable: true,
                ..
            })
        ));
        assert_eq!(gateway.state(), ConnectivityState::Unreachable);
        assert_eq!(
            gateway.next_probe_due(),
            Some(Duration::from_secs(7)),
            "the second probe failure doubles the gap from two to four seconds"
        );

        manual.advance_to(Duration::from_secs(7));
        let recovery = block_on(gateway.probe()).expect("recovery probe");
        assert_eq!(recovery, Duration::from_millis(2));
        assert_eq!(gateway.state(), ConnectivityState::Healthy);
        assert_eq!(gateway.recovery_epoch(), 1);
        assert_eq!(gateway.provider().ping_calls(), 3);
    }

    #[test]
    fn observed_refetch_backoff_matches_the_pinned_sequence_and_resets_after_recovery() {
        let provider = ScriptedProvider::new(vec![account(1, "Ada")]);
        let (manual, gateway) = gateway_with_manual_clock(provider);
        assert!(gateway.uses_observed_refetches());

        let gaps = [1_u64, 2, 4, 8, 16, 30, 30];
        gateway
            .provider()
            .push_reads([DataScript::RetryableTransport; 8]);

        let initial = block_on(gateway.get_list::<Accounts>(list_params()));
        assert!(matches!(
            initial,
            Err(DataError::Transport {
                retryable: true,
                ..
            })
        ));
        assert_eq!(gateway.state(), ConnectivityState::Degraded);
        assert_eq!(gateway.next_probe_due(), Some(Duration::from_secs(1)));

        let mut elapsed = 0_u64;
        for (attempt, gap) in gaps.iter().copied().enumerate() {
            elapsed += gap;
            manual.advance_to(Duration::from_secs(elapsed));
            assert_eq!(
                gateway.next_probe_due(),
                Some(Duration::from_secs(elapsed)),
                "observed refetch {attempt} must be due exactly {gap} seconds after the previous probe point"
            );
            assert!(gateway.probe_due());

            let refetch = block_on(gateway.get_list::<Accounts>(list_params()));
            assert!(matches!(
                refetch,
                Err(DataError::Transport {
                    retryable: true,
                    ..
                })
            ));
            if attempt == 0 {
                assert_eq!(gateway.state(), ConnectivityState::Degraded);
            } else {
                assert_eq!(
                    gateway.state(),
                    ConnectivityState::Unreachable,
                    "the third consecutive failure occurs on the second scheduled refetch"
                );
            }
            let next_gap = gaps.get(attempt + 1).copied().unwrap_or(30);
            assert_eq!(
                gateway.next_probe_due(),
                Some(Duration::from_secs(elapsed + next_gap)),
                "observed refetch {attempt} must leave a {next_gap} second gap to the next probe"
            );
        }
        assert_eq!(
            gateway.state(),
            ConnectivityState::Unreachable,
            "the exact schedule continues unchanged across the third-failure transition"
        );

        gateway.provider().push_reads([DataScript::Success]);
        manual.advance_to(Duration::from_secs(elapsed + 30));
        let recovery = block_on(gateway.get_list::<Accounts>(list_params()));
        assert!(recovery.is_ok());
        assert_eq!(gateway.state(), ConnectivityState::Healthy);
        assert_eq!(gateway.next_probe_due(), None);

        gateway.provider().push_reads([
            DataScript::RetryableTransport,
            DataScript::RetryableTransport,
        ]);
        let degraded_again_at = elapsed + 30;
        let degraded_again = block_on(gateway.get_list::<Accounts>(list_params()));
        assert!(degraded_again.is_err());
        assert_eq!(gateway.state(), ConnectivityState::Degraded);
        assert_eq!(
            gateway.next_probe_due(),
            Some(Duration::from_secs(degraded_again_at + 1)),
            "recovery must reset the first probe gap to one second"
        );

        manual.advance_to(Duration::from_secs(degraded_again_at + 1));
        let first_new_probe = block_on(gateway.get_list::<Accounts>(list_params()));
        assert!(first_new_probe.is_err());
        assert_eq!(
            gateway.next_probe_due(),
            Some(Duration::from_secs(degraded_again_at + 3)),
            "the reset schedule must continue with a two second second gap"
        );
    }

    #[test]
    fn provider_without_connectivity_probe_uses_the_next_observed_refetch() {
        let provider = ScriptedProvider::new(vec![account(1, "Ada")]);
        let (_manual, gateway) = gateway_with_manual_clock(provider);
        assert!(gateway.uses_observed_refetches());

        gateway.provider().push_reads([
            DataScript::RetryableTransport,
            DataScript::RetryableTransport,
            DataScript::RetryableTransport,
            DataScript::Success,
        ]);
        for _ in 0..3 {
            let result = block_on(gateway.get_list::<Accounts>(list_params()));
            assert!(matches!(
                result,
                Err(DataError::Transport {
                    retryable: true,
                    ..
                })
            ));
        }
        assert_eq!(gateway.state(), ConnectivityState::Unreachable);
        assert_eq!(gateway.recovery_epoch(), 0);

        let recovery = block_on(gateway.get_list::<Accounts>(list_params()));
        assert!(recovery.is_ok());
        assert_eq!(gateway.state(), ConnectivityState::Healthy);
        assert_eq!(gateway.recovery_epoch(), 1);
        assert_eq!(gateway.provider().read_calls(), 4);
    }

    #[test]
    fn gateway_unaffected_read_and_write_outcomes_do_not_change_state_or_timer() {
        let provider = ScriptedProvider::new(vec![account(1, "Ada")]);
        let (manual, gateway) = gateway_with_manual_clock(provider);
        gateway
            .provider()
            .push_reads([DataScript::RetryableTransport]);
        let first = block_on(gateway.get_list::<Accounts>(list_params()));
        assert!(matches!(
            first,
            Err(DataError::Transport {
                retryable: true,
                ..
            })
        ));
        assert_eq!(gateway.state(), ConnectivityState::Degraded);

        gateway.provider().push_reads([
            DataScript::Unauthenticated,
            DataScript::Forbidden,
            DataScript::NotFound,
            DataScript::UnsupportedQuery,
            DataScript::ProviderFailure,
        ]);
        for _ in 0..5 {
            let outcome = block_on(gateway.get_list::<Accounts>(list_params()));
            assert!(outcome.is_err());
            assert_eq!(gateway.state(), ConnectivityState::Degraded);
        }

        gateway
            .provider()
            .push_writes([MutationScript::Validation, MutationScript::Conflict]);
        let patch = update_patch("Grace");
        let previous = account(1, "Ada");
        let validation = block_on(gateway.update::<Accounts>(1, &patch, &previous));
        assert!(matches!(validation, Err(MutationError::Validation(_))));
        let conflict = block_on(gateway.update::<Accounts>(1, &patch, &previous));
        assert!(matches!(conflict, Err(MutationError::Conflict)));
        assert_eq!(gateway.provider().write_calls(), 2);
        assert_eq!(gateway.state(), ConnectivityState::Degraded);

        manual.advance(Duration::from_millis(14_999));
        assert_eq!(
            gateway.state(),
            ConnectivityState::Degraded,
            "unaffected outcomes must not restart the degraded timer"
        );
        manual.advance(Duration::from_millis(1));
        assert_eq!(
            gateway.state(),
            ConnectivityState::Unreachable,
            "the original 15 second degraded timer still fires"
        );
    }

    #[test]
    fn successful_write_while_degraded_is_a_recovery_free_success() {
        let provider = ScriptedProvider::new(vec![account(1, "Ada")]);
        let (_manual, gateway) = gateway_with_manual_clock(provider);
        gateway
            .provider()
            .push_reads([DataScript::RetryableTransport]);
        let first = block_on(gateway.get_list::<Accounts>(list_params()));
        assert!(first.is_err());
        assert_eq!(gateway.state(), ConnectivityState::Degraded);

        gateway.provider().push_writes([MutationScript::Success]);
        let patch = update_patch("Grace");
        let previous = account(1, "Ada");
        let updated = block_on(gateway.update::<Accounts>(1, &patch, &previous));
        assert!(updated.is_ok());
        assert_eq!(gateway.provider().write_calls(), 1);
        assert_eq!(gateway.state(), ConnectivityState::Healthy);
        assert_eq!(
            gateway.recovery_epoch(),
            0,
            "Degraded -> Healthy is not the Unreachable recovery that triggers the global staleness pass"
        );
    }

    #[test]
    fn per_item_bulk_transport_failure_feeds_the_connectivity_machine() {
        let provider = ScriptedProvider::new(vec![account(1, "Ada")]);
        let (_manual, gateway) = gateway_with_manual_clock(provider);
        gateway
            .provider()
            .push_writes([MutationScript::PartialRetryableBulk]);
        let payloads = ["one".to_owned(), "two".to_owned()];

        let bulk = block_on(gateway.create_many::<Accounts>(&payloads)).expect("bulk result");
        assert_eq!(bulk.errors.len(), 1);
        assert_eq!(gateway.provider().write_calls(), 1);
        assert_eq!(
            gateway.state(),
            ConnectivityState::Degraded,
            "loop-fallback per-item transport failures are connectivity inputs"
        );
    }

    #[test]
    fn every_write_form_fails_fast_while_unreachable_without_a_provider_call() {
        let provider = ScriptedProvider::new(vec![account(1, "Ada")]);
        let (_manual, gateway) = gateway_with_manual_clock(provider);
        gateway
            .provider()
            .push_reads([DataScript::NonRetryableTransport]);
        let result = block_on(gateway.get_list::<Accounts>(list_params()));
        assert!(matches!(
            result,
            Err(DataError::Transport {
                retryable: false,
                ..
            })
        ));
        assert_eq!(gateway.state(), ConnectivityState::Unreachable);

        let payload = "new".to_owned();
        let payloads = [payload.clone()];
        let patch = update_patch("Grace");
        let previous = account(1, "Ada");
        let ids = [1_u64];

        assert_unreachable_result(&block_on(gateway.create::<Accounts>(&payload)));
        assert_unreachable_result(&block_on(gateway.update::<Accounts>(1, &patch, &previous)));
        assert_unreachable_result(&block_on(gateway.delete::<Accounts>(1, &previous)));
        assert_unreachable_result(&block_on(gateway.create_many::<Accounts>(&payloads)));
        assert_unreachable_result(&block_on(gateway.update_many::<Accounts>(&ids, &patch)));
        assert_unreachable_result(&block_on(gateway.delete_many::<Accounts>(&ids)));

        assert_eq!(
            gateway.provider().write_calls(),
            0,
            "an Unreachable gateway must not contact the Provider for any write form"
        );
        assert_eq!(gateway.state(), ConnectivityState::Unreachable);
    }

    #[test]
    fn retryable_write_failure_is_dispatched_exactly_once_and_never_retried() {
        let (mut replica, _key, original) = seeded_replica();
        let provider = ScriptedProvider::new(vec![original.clone()]);
        let (_manual, gateway) = gateway_with_manual_clock(provider);
        gateway
            .provider()
            .push_writes([MutationScript::Data(DataScript::RetryableTransport)]);

        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(1));
        let patch = update_patch("Grace");
        let optimistic = account(1, "Grace");
        let mid = coordinator.stage_update(&mut replica, 1, patch, original, optimistic);
        coordinator.advance(Duration::from_secs(1));
        let settlements = block_on(coordinator.dispatch_due(&mut replica, &gateway));

        assert_eq!(settlements.len(), 1);
        assert_eq!(settlements[0].0, mid);
        assert!(matches!(settlements[0].1, Settlement::Failed { .. }));
        assert_eq!(gateway.provider().write_calls(), 1);
        assert_eq!(
            gateway.state(),
            ConnectivityState::Degraded,
            "the single write outcome is recorded, but core must not retry it"
        );
    }

    #[test]
    fn mutation_dispatch_due_and_due_all_fail_fast_with_input_preserved() {
        let (mut replica, _key, original) = seeded_replica();
        let provider = ScriptedProvider::new(vec![original.clone()]);
        let (_manual, gateway) = gateway_with_manual_clock(provider);
        gateway
            .provider()
            .push_reads([DataScript::NonRetryableTransport]);
        let _ = block_on(gateway.get_list::<Accounts>(list_params()));
        assert_eq!(gateway.state(), ConnectivityState::Unreachable);

        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(1));
        let first_patch = update_patch("Grace");
        let first_mid = coordinator.stage_update(
            &mut replica,
            1,
            first_patch,
            original.clone(),
            account(1, "Grace"),
        );
        coordinator.advance(Duration::from_secs(1));
        let settlements = block_on(coordinator.dispatch_due(&mut replica, &gateway));

        assert_eq!(settlements.len(), 1);
        assert_eq!(settlements[0].0, first_mid);
        let Settlement::Failed {
            error,
            patch,
            previous,
        } = &settlements[0].1
        else {
            panic!("expected preserved-input Failed settlement");
        };
        assert_unreachable_error(error);
        assert_eq!(
            patch.get(AccountField::Name),
            Some(&FilterValue::Text("Grace".to_owned()))
        );
        assert_eq!(previous, &original);
        assert_eq!(gateway.provider().write_calls(), 0);

        let second_mid = coordinator.stage_update(
            &mut replica,
            1,
            update_patch("Lin"),
            original.clone(),
            account(1, "Lin"),
        );
        coordinator.advance(Duration::from_secs(1));
        let full = block_on(coordinator.dispatch_due_all(&mut replica, &gateway));

        assert_eq!(full.len(), 1);
        assert_eq!(full[0].0, second_mid);
        let FullSettlement::Failed {
            kind,
            error,
            patch,
            previous,
            ..
        } = &full[0].1
        else {
            panic!("expected preserved-input FullSettlement::Failed");
        };
        assert_eq!(*kind, crate::mutation::MutationKind::Update);
        assert_unreachable_error(error);
        assert_eq!(
            patch
                .as_ref()
                .expect("update patch preserved")
                .get(AccountField::Name),
            Some(&FilterValue::Text("Lin".to_owned()))
        );
        assert_eq!(previous.as_ref(), Some(&original));
        assert_eq!(
            gateway.provider().write_calls(),
            0,
            "both dispatch entry points must fail fast without Provider contact"
        );
    }

    #[test]
    fn unreachable_recovery_marks_observed_warm_queries_stale_and_refetch_keeps_rows_readable() {
        let original = account(1, "Ada");
        let provider = ScriptedProvider::new(vec![original.clone()]);
        let (_manual, gateway) = gateway_with_manual_clock(provider);
        let recovery_transitions = Arc::new(Mutex::new(Vec::new()));
        let hook_transitions = Arc::clone(&recovery_transitions);
        gateway.register_recovery_hook(move |transition| {
            lock_unpoisoned(&hook_transitions).push(transition);
        });

        let mut replica = Replica::<Accounts>::new(|row| row.id);
        let key = QueryKey::from_query(&Query::<Accounts>::new());
        let issued = block_on(replica.fetch_window(
            key.clone(),
            Window::Range { offset: 0, len: 1 },
            &gateway,
        ))
        .expect("initial fetch");
        assert_eq!(issued, 1);
        assert_eq!(row_name(&replica, &key, 0), "Ada");

        let mut freshness = FreshnessTracker::<Accounts>::new(Duration::from_secs(60));
        let _observation = freshness.observe(&key);
        let mut connectivity_changes = gateway.subscribe();

        gateway.provider().push_reads([
            DataScript::RetryableTransport,
            DataScript::RetryableTransport,
            DataScript::RetryableTransport,
            DataScript::Success,
            DataScript::Success,
        ]);

        for attempt in 0..3 {
            let failed = block_on(gateway.get_list::<Accounts>(list_params()));
            assert!(matches!(
                failed,
                Err(DataError::Transport {
                    retryable: true,
                    ..
                })
            ));
            if attempt == 0 {
                assert_eq!(
                    block_on(connectivity_changes.changed()),
                    ConnectivityState::Degraded
                );
                replica.invalidate_all();
                assert!(
                    replica.entry(&key).expect("entry").is_stale(),
                    "the composition layer can mark warm entries stale as soon as connectivity degrades"
                );
            }
            assert_eq!(
                row_name(&replica, &key, 0),
                "Ada",
                "warm rows stay readable during degraded connectivity (attempt {attempt})"
            );
        }
        assert_eq!(gateway.state(), ConnectivityState::Unreachable);
        assert_eq!(
            row_name(&replica, &key, 0),
            "Ada",
            "warm rows stay readable while Unreachable"
        );

        let epoch_before = gateway.recovery_epoch();
        let recovered = block_on(gateway.get_one::<Accounts>(1)).expect("recovery read");
        assert_eq!(recovered, original);
        assert_eq!(gateway.state(), ConnectivityState::Healthy);
        assert_eq!(gateway.recovery_epoch(), epoch_before + 1);
        let transitions = lock_unpoisoned(&recovery_transitions).clone();
        assert_eq!(transitions.len(), 1);
        assert!(transitions[0].recovered_from_unreachable);

        let observed = mark_stale_on_connectivity_recovery(&mut replica, &freshness);
        assert_eq!(observed, vec![key.clone()]);
        assert!(replica.entry(&key).expect("entry").is_stale());
        assert_eq!(
            row_name(&replica, &key, 0),
            "Ada",
            "the global staleness pass must not make warm rows unreadable"
        );

        let refetches = block_on(replica.fetch_window(
            key.clone(),
            Window::Range { offset: 0, len: 1 },
            &gateway,
        ))
        .expect("observed refetch");
        assert_eq!(refetches, 1);
        assert!(!replica.entry(&key).expect("entry").is_stale());
        assert_eq!(row_name(&replica, &key, 0), "Ada");
    }

    #[test]
    fn two_independent_bindings_never_share_connectivity_state() {
        let first_provider = ScriptedProvider::new(vec![account(1, "Ada")]);
        let second_provider = ScriptedProvider::new(vec![account(2, "Grace")]);
        let (_manual_a, first) = gateway_with_manual_clock(first_provider);
        let (_manual_b, second) = gateway_with_manual_clock(second_provider);

        first
            .provider()
            .push_reads([DataScript::NonRetryableTransport]);
        let first_result = block_on(first.get_list::<Accounts>(list_params()));
        assert!(matches!(
            first_result,
            Err(DataError::Transport {
                retryable: false,
                ..
            })
        ));

        assert_eq!(first.state(), ConnectivityState::Unreachable);
        assert_eq!(second.state(), ConnectivityState::Healthy);
        assert_eq!(second.recovery_epoch(), 0);

        let second_result = block_on(second.get_list::<Accounts>(list_params()));
        assert!(second_result.is_ok());
        assert_eq!(first.state(), ConnectivityState::Unreachable);
        assert_eq!(second.state(), ConnectivityState::Healthy);
    }
}
