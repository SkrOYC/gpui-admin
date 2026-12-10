//! Minimal Mutation Coordinator (R3): staged optimistic overlays, undo window
//! with zero-dispatch revocation, provider dispatch, and confirm/rollback
//! settlement (ADR-005, ADR-009).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use crate::provider::{DataProvider, MutationError, Resource, UpdatePatch};
use crate::replica::Replica;

/// Default undo window duration when not overridden per Resource.
pub const DEFAULT_UNDO_WINDOW: Duration = Duration::from_secs(5);

/// Stable identifier for one staged mutation in a [`MutationCoordinator`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MutationId(u64);

impl MutationId {
    /// Raw monotonic sequence number.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// Lifecycle state of a mutation (ADR-005).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MutationState {
    /// Overlay is staged on the replica; undo window is running and nothing has
    /// been dispatched to the provider.
    Staged,
    /// Undo window elapsed; mutation is dispatched to the provider.
    InFlight,
    /// Provider confirmed; canonical truth installed and overlay graduated.
    Confirmed,
    /// Provider rejected or failed; overlay rolled back by subtraction.
    RolledBack,
    /// Operator revoked during the undo window; overlay removed and never dispatched.
    Revoked,
}

/// Outcome of dispatching a due mutation to a [`DataProvider`].
pub enum Settlement<R: Resource> {
    /// Provider confirmed the mutation; canonical truth installed into replica.
    Confirmed(Arc<R::Record>),
    /// Backend validation failed; overlay rolled back and errors routed to fields.
    FieldValidation {
        /// Typed per-field validation errors from the backend.
        errors: Vec<(R::Field, String)>,
        /// Preserved sparse patch for in-place retry/correction.
        patch: UpdatePatch<R>,
        /// Baseline record at the time of save.
        previous: R::Record,
    },
    /// Other rejection or transport failure; overlay rolled back, input preserved.
    Failed {
        /// Provider error taxonomy value.
        error: MutationError<R>,
        /// Preserved sparse patch for retry or discard.
        patch: UpdatePatch<R>,
        /// Baseline record at the time of save.
        previous: R::Record,
    },
}

impl<R: Resource> fmt::Debug for Settlement<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Confirmed(_) => f.debug_tuple("Confirmed").field(&R::KEY).finish(),
            Self::FieldValidation { errors, patch, .. } => f
                .debug_struct("FieldValidation")
                .field("errors", errors)
                .field("patch", patch)
                .finish_non_exhaustive(),
            Self::Failed { error, patch, .. } => f
                .debug_struct("Failed")
                .field("error", error)
                .field("patch", patch)
                .finish_non_exhaustive(),
        }
    }
}

struct PendingUpdate<R: Resource> {
    id: R::Id,
    patch: UpdatePatch<R>,
    previous: R::Record,
    due_at: Duration,
}

/// Minimal Mutation Coordinator for a single [`Resource`].
///
/// Uses an explicit logical clock (`now` + [`Self::advance`]) so the undo
/// window is deterministic in headless tests and driven by timers in the UI.
pub struct MutationCoordinator<R: Resource> {
    undo_window: Duration,
    now: Duration,
    next_id: u64,
    states: BTreeMap<MutationId, MutationState>,
    staged: BTreeMap<MutationId, PendingUpdate<R>>,
}

impl<R: Resource> MutationCoordinator<R> {
    /// Creates a coordinator with the given `undo_window` duration.
    #[must_use]
    pub fn new(undo_window: Duration) -> Self {
        Self {
            undo_window,
            now: Duration::ZERO,
            next_id: 1,
            states: BTreeMap::new(),
            staged: BTreeMap::new(),
        }
    }

    /// The configured undo window duration.
    #[must_use]
    pub const fn undo_window(&self) -> Duration {
        self.undo_window
    }

    /// Current logical clock position.
    #[must_use]
    pub const fn now(&self) -> Duration {
        self.now
    }

    /// Advances the logical clock by `delta`.
    pub fn advance(&mut self, delta: Duration) {
        self.now = self.now.saturating_add(delta);
    }

    /// Current lifecycle state of `mutation_id`, if known.
    #[must_use]
    pub fn state(&self, mutation_id: MutationId) -> Option<MutationState> {
        self.states.get(&mutation_id).copied()
    }

    /// Whether `mutation_id` is still in its undo window and eligible to dispatch.
    #[must_use]
    pub fn is_due(&self, mutation_id: MutationId) -> bool {
        self.staged
            .get(&mutation_id)
            .is_some_and(|pending| self.now >= pending.due_at)
    }

    /// Number of staged mutations currently waiting in their undo window.
    #[must_use]
    pub fn staged_count(&self) -> usize {
        self.staged.len()
    }

    /// Stages an optimistic update: immediately installs `optimistic` as an
    /// overlay on `replica` (visible within one frame, NFC-03) and starts the
    /// undo window without dispatching to any provider.
    pub fn stage_update(
        &mut self,
        replica: &mut Replica<R>,
        id: R::Id,
        patch: UpdatePatch<R>,
        previous: R::Record,
        optimistic: R::Record,
    ) -> MutationId {
        let mutation_id = MutationId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);

        replica.stage_overlay(id.clone(), optimistic);

        self.states.insert(mutation_id, MutationState::Staged);
        self.staged.insert(
            mutation_id,
            PendingUpdate {
                id,
                patch,
                previous,
                due_at: self.now.saturating_add(self.undo_window),
            },
        );
        mutation_id
    }

    /// Revokes a staged mutation during its undo window.
    ///
    /// Removes the staged overlay from `replica` by subtraction (restoring
    /// server truth) and ensures the mutation is never dispatched. Returns
    /// `true` if the mutation was staged and revoked, or `false` if it was
    /// already dispatched, settled, revoked, or unknown.
    pub fn revoke(&mut self, replica: &mut Replica<R>, mutation_id: MutationId) -> bool {
        let Some(pending) = self.staged.remove(&mutation_id) else {
            return false;
        };
        self.states.insert(mutation_id, MutationState::Revoked);
        replica.clear_overlay(&pending.id);
        true
    }

    /// Dispatches every staged mutation whose undo window has elapsed, in
    /// staging order, settling each as confirmed or rolled back.
    pub async fn dispatch_due<P: DataProvider>(
        &mut self,
        replica: &mut Replica<R>,
        provider: &P,
    ) -> Vec<(MutationId, Settlement<R>)> {
        let due_ids: Vec<MutationId> = self
            .staged
            .iter()
            .filter(|(_, pending)| self.now >= pending.due_at)
            .map(|(id, _)| *id)
            .collect();

        let mut settlements = Vec::with_capacity(due_ids.len());
        for mutation_id in due_ids {
            if let Some(settlement) = self.dispatch_one(mutation_id, replica, provider).await {
                settlements.push((mutation_id, settlement));
            }
        }
        settlements
    }

    async fn dispatch_one<P: DataProvider>(
        &mut self,
        mutation_id: MutationId,
        replica: &mut Replica<R>,
        provider: &P,
    ) -> Option<Settlement<R>> {
        let pending = self.staged.remove(&mutation_id)?;
        self.states.insert(mutation_id, MutationState::InFlight);

        match provider
            .update::<R>(pending.id.clone(), &pending.patch, &pending.previous)
            .await
        {
            Ok(canonical) => {
                let arc = replica.confirm_record(pending.id, canonical);
                self.states.insert(mutation_id, MutationState::Confirmed);
                Some(Settlement::Confirmed(arc))
            }
            Err(MutationError::Validation(errors)) => {
                replica.clear_overlay(&pending.id);
                self.states.insert(mutation_id, MutationState::RolledBack);
                Some(Settlement::FieldValidation {
                    errors,
                    patch: pending.patch,
                    previous: pending.previous,
                })
            }
            Err(error) => {
                replica.clear_overlay(&pending.id);
                self.states.insert(mutation_id, MutationState::RolledBack);
                Some(Settlement::Failed {
                    error,
                    patch: pending.patch,
                    previous: pending.previous,
                })
            }
        }
    }
}

impl<R: Resource> Default for MutationCoordinator<R> {
    fn default() -> Self {
        Self::new(DEFAULT_UNDO_WINDOW)
    }
}

impl<R: Resource> fmt::Debug for MutationCoordinator<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MutationCoordinator")
            .field("resource", &R::KEY)
            .field("undo_window", &self.undo_window)
            .field("now", &self.now)
            .field("staged_count", &self.staged.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod minimal {
    use std::future::Future;
    use std::pin::pin;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};
    use std::time::Duration;

    use super::*;
    use crate::provider::{
        BulkResult, Capabilities, DataError, DataProvider, FieldIdent, FilterValue, GetListParams,
        GetListResult, MutationError, Query, Resource, UpdatePatch, Window,
    };
    use crate::replica::{QueryKey, Replica};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
                return output;
            }
            std::thread::yield_now();
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct Account {
        id: u64,
        name: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[allow(dead_code)]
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

    enum UpdateBehavior {
        ConfirmWithSuffix(&'static str),
        ValidationError(&'static str),
        Conflict,
    }

    struct TestProvider {
        update_calls: AtomicUsize,
        behavior: Mutex<UpdateBehavior>,
    }

    impl TestProvider {
        fn new(behavior: UpdateBehavior) -> Self {
            Self {
                update_calls: AtomicUsize::new(0),
                behavior: Mutex::new(behavior),
            }
        }

        fn update_calls(&self) -> usize {
            self.update_calls.load(Ordering::SeqCst)
        }
    }

    impl DataProvider for TestProvider {
        fn capabilities(&self) -> Capabilities {
            Capabilities::minimal()
        }

        fn get_list<R: Resource>(
            &self,
            _params: GetListParams<R>,
        ) -> impl Future<Output = Result<GetListResult<R>, DataError>> + Send {
            std::future::ready(Ok(GetListResult {
                items: Vec::new(),
                total: Some(0),
                next: None,
            }))
        }

        fn get_one<R: Resource>(
            &self,
            _id: R::Id,
        ) -> impl Future<Output = Result<R::Record, DataError>> + Send {
            std::future::ready(Err(DataError::NotFound))
        }

        fn get_many<R: Resource>(
            &self,
            _ids: &[R::Id],
        ) -> impl Future<Output = Result<Vec<R::Record>, DataError>> + Send {
            std::future::ready(Ok(Vec::new()))
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn create<R: Resource>(
            &self,
            _payload: &R::CreatePayload,
        ) -> Result<R::Record, MutationError<R>> {
            Err(DataError::unsupported("create").into())
        }

        fn update<R: Resource>(
            &self,
            _id: R::Id,
            patch: &UpdatePatch<R>,
            previous: &R::Record,
        ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send {
            self.update_calls.fetch_add(1, Ordering::SeqCst);
            let outcome: Result<R::Record, Result<&'static str, ()>> =
                match &*self.behavior.lock().expect("lock") {
                    UpdateBehavior::ConfirmWithSuffix(suffix) => {
                        let mut acc: Account =
                            serde_json::from_value(serde_json::to_value(previous).expect("ser"))
                                .expect("de");
                        if let Some(FilterValue::Text(new_name)) = patch.get_index(1) {
                            acc.name = format!("{new_name}{suffix}");
                        }
                        let rec = serde_json::from_value(serde_json::to_value(acc).expect("ser"))
                            .expect("de");
                        Ok(rec)
                    }
                    UpdateBehavior::ValidationError(msg) => Err(Ok(*msg)),
                    UpdateBehavior::Conflict => Err(Err(())),
                };
            async move {
                match outcome {
                    Ok(rec) => Ok(rec),
                    Err(Ok(msg)) => Err(DataError::provider(msg).into()),
                    Err(Err(())) => Err(MutationError::Conflict),
                }
            }
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn delete<R: Resource>(
            &self,
            _id: R::Id,
            _previous: &R::Record,
        ) -> Result<(), MutationError<R>> {
            Err(DataError::unsupported("delete").into())
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn create_many<R: Resource>(
            &self,
            _payloads: &[R::CreatePayload],
        ) -> Result<BulkResult<R, R::Record>, MutationError<R>> {
            Err(DataError::unsupported("create_many").into())
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn update_many<R: Resource>(
            &self,
            _ids: &[R::Id],
            _patch: &UpdatePatch<R>,
        ) -> Result<BulkResult<R, ()>, MutationError<R>> {
            Err(DataError::unsupported("update_many").into())
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn delete_many<R: Resource>(
            &self,
            _ids: &[R::Id],
        ) -> Result<BulkResult<R, ()>, MutationError<R>> {
            Err(DataError::unsupported("delete_many").into())
        }
    }

    fn seeded_replica() -> (Replica<Accounts>, QueryKey<Accounts>, Account) {
        let mut replica = Replica::<Accounts>::new(|a| a.id);
        let key = QueryKey::from_query(&Query::new());
        let original = Account {
            id: 1,
            name: "Ada".to_owned(),
        };
        let tickets = replica.plan_demand(key.clone(), Window::Range { offset: 0, len: 1 });
        replica
            .complete_fetch(
                &tickets[0],
                Ok(GetListResult {
                    items: vec![original.clone()],
                    total: Some(1),
                    next: None,
                }),
            )
            .expect("install");
        (replica, key, original)
    }

    #[test]
    fn revoke_within_undo_window_restores_original_and_dispatches_zero_calls() {
        let (mut replica, key, original) = seeded_replica();
        let provider = TestProvider::new(UpdateBehavior::ConfirmWithSuffix(""));
        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(5));

        let patch = UpdatePatch::<Accounts>::new()
            .with(AccountField::Name, FilterValue::Text("Grace".into()));
        let optimistic = Account {
            id: 1,
            name: "Grace".to_owned(),
        };

        let mid = coordinator.stage_update(&mut replica, 1, patch, original, optimistic);
        assert_eq!(coordinator.state(mid), Some(MutationState::Staged));
        assert!(replica.store().has_overlay(&1));
        assert_eq!(
            replica
                .entry(&key)
                .expect("entry")
                .row(0, replica.store())
                .expect("row")
                .expect("ok")
                .name,
            "Grace"
        );

        // Advance partially (still within 5s undo window) and revoke.
        coordinator.advance(Duration::from_secs(2));
        assert!(coordinator.revoke(&mut replica, mid));
        assert_eq!(coordinator.state(mid), Some(MutationState::Revoked));
        assert!(!replica.store().has_overlay(&1));
        assert_eq!(
            replica
                .entry(&key)
                .expect("entry")
                .row(0, replica.store())
                .expect("row")
                .expect("ok")
                .name,
            "Ada"
        );

        // Even after advancing past the window, nothing is dispatched.
        coordinator.advance(Duration::from_secs(10));
        let settled = block_on(coordinator.dispatch_due(&mut replica, &provider));
        assert!(settled.is_empty());
        assert_eq!(provider.update_calls(), 0);
    }

    #[test]
    fn confirm_graduates_overlay_and_installs_canonical_value() {
        let (mut replica, key, original) = seeded_replica();
        let provider = TestProvider::new(UpdateBehavior::ConfirmWithSuffix(" (canonical)"));
        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(5));

        let patch = UpdatePatch::<Accounts>::new()
            .with(AccountField::Name, FilterValue::Text("Grace".into()));
        let optimistic = Account {
            id: 1,
            name: "Grace".to_owned(),
        };

        let mid = coordinator.stage_update(&mut replica, 1, patch, original, optimistic);
        assert!(replica.store().has_overlay(&1));

        // Before window elapses, dispatch_due sends nothing.
        coordinator.advance(Duration::from_secs(4));
        assert!(block_on(coordinator.dispatch_due(&mut replica, &provider)).is_empty());
        assert_eq!(provider.update_calls(), 0);

        // Window elapses -> dispatch and confirm.
        coordinator.advance(Duration::from_secs(1));
        let settled = block_on(coordinator.dispatch_due(&mut replica, &provider));
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].0, mid);
        assert!(matches!(settled[0].1, Settlement::Confirmed(_)));
        assert_eq!(coordinator.state(mid), Some(MutationState::Confirmed));
        assert_eq!(provider.update_calls(), 1);

        // Overlay graduated and list shows canonical value.
        assert!(!replica.store().has_overlay(&1));
        assert_eq!(
            replica
                .entry(&key)
                .expect("entry")
                .row(0, replica.store())
                .expect("row")
                .expect("ok")
                .name,
            "Grace (canonical)"
        );
        // Revoke after confirmation is a no-op.
        assert!(!coordinator.revoke(&mut replica, mid));
    }

    #[test]
    fn rejection_rolls_back_overlay_and_preserves_patch() {
        let (mut replica, key, original) = seeded_replica();
        let provider = TestProvider::new(UpdateBehavior::Conflict);
        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(3));

        let patch = UpdatePatch::<Accounts>::new()
            .with(AccountField::Name, FilterValue::Text("Grace".into()));
        let optimistic = Account {
            id: 1,
            name: "Grace".to_owned(),
        };

        let mid = coordinator.stage_update(&mut replica, 1, patch, original, optimistic);
        coordinator.advance(Duration::from_secs(3));
        let settled = block_on(coordinator.dispatch_due(&mut replica, &provider));

        assert_eq!(settled.len(), 1);
        assert_eq!(coordinator.state(mid), Some(MutationState::RolledBack));
        let Settlement::Failed {
            error,
            patch: preserved,
            previous,
        } = &settled[0].1
        else {
            panic!("expected Failed settlement");
        };
        assert!(matches!(error, MutationError::Conflict));
        assert_eq!(
            preserved.get(AccountField::Name),
            Some(&FilterValue::Text("Grace".into()))
        );
        assert_eq!(previous.name, "Ada");

        // Overlay rolled back; server truth restored in list.
        assert!(!replica.store().has_overlay(&1));
        assert_eq!(
            replica
                .entry(&key)
                .expect("entry")
                .row(0, replica.store())
                .expect("row")
                .expect("ok")
                .name,
            "Ada"
        );
    }

    #[test]
    fn provider_error_also_rolls_back_overlay() {
        let (mut replica, _, original) = seeded_replica();
        let provider = TestProvider::new(UpdateBehavior::ValidationError("server error"));
        let mut coordinator = MutationCoordinator::<Accounts>::new(Duration::from_secs(1));

        let patch = UpdatePatch::<Accounts>::new()
            .with(AccountField::Name, FilterValue::Text("Grace".into()));
        let optimistic = Account {
            id: 1,
            name: "Grace".to_owned(),
        };

        let mid = coordinator.stage_update(&mut replica, 1, patch, original, optimistic);
        coordinator.advance(Duration::from_secs(1));
        let settled = block_on(coordinator.dispatch_due(&mut replica, &provider));
        assert_eq!(settled.len(), 1);
        assert_eq!(coordinator.state(mid), Some(MutationState::RolledBack));
        assert!(!replica.store().has_overlay(&1));
    }
}
