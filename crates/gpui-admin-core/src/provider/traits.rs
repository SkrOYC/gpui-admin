//! The Provider contract (ADR-003: async fn in trait; used generically, never dyn).

use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::sync::Arc;

use super::capabilities::Capabilities;
use super::error::{DataError, MutationError};
use super::query::{GetListParams, GetListResult};
use super::types::{Resource, UpdatePatch};

/// Sole communication path to a Backend (CAP-044). Constructed with an injected
/// `Arc<dyn gpui_http_client::HttpClient>` where transport is HTTP; the contract
/// itself is transport-agnostic.
///
/// Bulk forms: Providers WITHOUT native bulk support loop the singular
/// methods internally; per-item outcomes follow singular semantics and are
/// reported per item in [`BulkResult`]. A wholesale `Err` means nothing was
/// dispatched (fail-fast validation or an up-front capability rejection).
/// ConditionalUpdate does not extend to bulk: a Provider whose Backend
/// requires per-record preconditions for update/delete fails fast, before
/// touching any Record, with `MutationError::Data(DataError::UnsupportedQuery)`
/// naming the limitation, and triggers no conflict recovery (CAP-026 is
/// singular-only).
pub trait DataProvider: Send + Sync + 'static {
    /// Static declaration of Backend cooperation (CAP-045). Absence of a
    /// capability MUST degrade richness only, never correctness.
    fn capabilities(&self) -> Capabilities;

    /// Reads one window of a Query.
    fn get_list<R: Resource>(
        &self,
        params: GetListParams<R>,
    ) -> impl Future<Output = Result<GetListResult<R>, DataError>> + Send;

    /// Reads one Record; `DataError::NotFound` when absent.
    fn get_one<R: Resource>(
        &self,
        id: R::Id,
    ) -> impl Future<Output = Result<R::Record, DataError>> + Send;

    /// Reads the Records with the given ids; absent ids are omitted.
    fn get_many<R: Resource>(
        &self,
        ids: &[R::Id],
    ) -> impl Future<Output = Result<Vec<R::Record>, DataError>> + Send;

    /// Creates one Record and returns it as stored.
    fn create<R: Resource>(
        &self,
        payload: &R::CreatePayload,
    ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send;

    /// Sparse patch + previous baseline (ADR-009). PATCH dialects send `patch`;
    /// PUT dialects reconstruct `previous + patch`. ConditionalUpdate derives
    /// its precondition from `previous`.
    fn update<R: Resource>(
        &self,
        id: R::Id,
        patch: &UpdatePatch<R>,
        previous: &R::Record,
    ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send;

    /// Deletes one Record; ConditionalUpdate derives its precondition from `previous`.
    fn delete<R: Resource>(
        &self,
        id: R::Id,
        previous: &R::Record,
    ) -> impl Future<Output = Result<(), MutationError<R>>> + Send;

    /// Creates many Records; per-item outcomes in request order.
    fn create_many<R: Resource>(
        &self,
        payloads: &[R::CreatePayload],
    ) -> impl Future<Output = Result<BulkResult<R, R::Record>, MutationError<R>>> + Send;

    /// Applies one patch to many Records; per-item outcomes in request order.
    fn update_many<R: Resource>(
        &self,
        ids: &[R::Id],
        patch: &UpdatePatch<R>,
    ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send;

    /// Deletes many Records; per-item outcomes in request order.
    fn delete_many<R: Resource>(
        &self,
        ids: &[R::Id],
    ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send;
}

/// Per-item bulk outcome (request order preserved).
pub struct BulkResult<R: Resource, T> {
    /// Succeeded items: (index into the request, payload/ack).
    pub ok: Vec<(usize, T)>,
    /// Failed items: (index into the request, error). Never overlaps `ok`.
    pub errors: Vec<(usize, MutationError<R>)>,
}

impl<R: Resource, T> BulkResult<R, T> {
    /// No outcomes yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            ok: Vec::new(),
            errors: Vec::new(),
        }
    }

    /// Whether every item succeeded.
    #[must_use]
    pub fn is_complete_success(&self) -> bool {
        self.errors.is_empty()
    }

    /// Number of items reported.
    #[must_use]
    pub fn len(&self) -> usize {
        self.ok.len() + self.errors.len()
    }

    /// Whether no item was reported.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<R: Resource, T> Default for BulkResult<R, T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Collects singular outcomes, in request order, into per-item results: the
/// loop-fallback shape for Providers without native bulk support.
impl<R: Resource, T> FromIterator<Result<T, MutationError<R>>> for BulkResult<R, T> {
    fn from_iter<I: IntoIterator<Item = Result<T, MutationError<R>>>>(iter: I) -> Self {
        let mut result = Self::new();
        for (index, outcome) in iter.into_iter().enumerate() {
            match outcome {
                Ok(value) => result.ok.push((index, value)),
                Err(err) => result.errors.push((index, err)),
            }
        }
        result
    }
}

impl<R: Resource, T: fmt::Debug> fmt::Debug for BulkResult<R, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BulkResult")
            .field("ok", &self.ok)
            .field("errors", &self.errors)
            .finish()
    }
}

/// Implemented only when `capabilities().change_feed` (P1: CAP-050).
pub trait SyncProvider: DataProvider {
    /// Subscribe to a Resource's change feed. Delivery: at-least-once, unordered.
    /// Reconnect contract: any interruption ⇒ core marks all warm queries stale.
    fn subscribe<R: Resource>(
        &self,
        sink: FeedSink<R>,
    ) -> impl Future<Output = Result<FeedSubscription, DataError>> + Send;
}

/// One change-feed event.
pub enum FeedEvent<R: Resource> {
    /// A Record was created or updated.
    Upserted(R::Record),
    /// A Record was deleted.
    Deleted(R::Id),
}

impl<R: Resource> Clone for FeedEvent<R> {
    fn clone(&self) -> Self {
        match self {
            Self::Upserted(record) => Self::Upserted(record.clone()),
            Self::Deleted(id) => Self::Deleted(id.clone()),
        }
    }
}

/// Where a Provider delivers change-feed events; opaque sender.
pub struct FeedSink<R: Resource> {
    deliver: Arc<dyn Fn(FeedEvent<R>) + Send + Sync>,
    _marker: PhantomData<fn() -> R>,
}

impl<R: Resource> FeedSink<R> {
    /// A sink that hands each event to `deliver`.
    pub fn new(deliver: impl Fn(FeedEvent<R>) + Send + Sync + 'static) -> Self {
        Self {
            deliver: Arc::new(deliver),
            _marker: PhantomData,
        }
    }

    /// Delivers one event.
    pub fn send(&self, event: FeedEvent<R>) {
        (self.deliver)(event);
    }
}

impl<R: Resource> Clone for FeedSink<R> {
    fn clone(&self) -> Self {
        Self {
            deliver: Arc::clone(&self.deliver),
            _marker: PhantomData,
        }
    }
}

impl<R: Resource> fmt::Debug for FeedSink<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FeedSink")
            .field("resource", &R::KEY)
            .finish_non_exhaustive()
    }
}

/// A live subscription; dropping it unsubscribes.
pub struct FeedSubscription {
    on_drop: Option<Box<dyn FnOnce() + Send>>,
}

impl FeedSubscription {
    /// A subscription that runs `unsubscribe` when dropped.
    pub fn new(unsubscribe: impl FnOnce() + Send + 'static) -> Self {
        Self {
            on_drop: Some(Box::new(unsubscribe)),
        }
    }
}

impl Drop for FeedSubscription {
    fn drop(&mut self) {
        if let Some(unsubscribe) = self.on_drop.take() {
            unsubscribe();
        }
    }
}

impl fmt::Debug for FeedSubscription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FeedSubscription").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::capabilities::PaginationMode;
    use crate::provider::query::{FilterValue, Window};
    use crate::provider::test_support::block_on;
    use crate::provider::types::tests::{ContactField, Contacts};
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    /// A Backend without native bulk support: every bulk form loops the
    /// singular dispatch path, recording each dispatch.
    #[derive(Default)]
    struct LoopingBackend {
        dispatched: Mutex<Vec<String>>,
        missing: Vec<String>,
    }

    impl LoopingBackend {
        fn dispatch(&self, op: &str, id: &str) -> Result<(), DataError> {
            self.dispatched
                .lock()
                .map_err(|_| DataError::provider("poisoned"))?
                .push(format!("{op}:{id}"));
            if self.missing.iter().any(|m| m == id) {
                return Err(DataError::NotFound);
            }
            Ok(())
        }
    }

    impl DataProvider for LoopingBackend {
        fn capabilities(&self) -> Capabilities {
            Capabilities::minimal()
        }

        fn get_list<R: Resource>(
            &self,
            _params: GetListParams<R>,
        ) -> impl Future<Output = Result<GetListResult<R>, DataError>> + Send {
            std::future::ready(Ok(GetListResult {
                items: Vec::new(),
                total: None,
                next: None,
                drifted: Vec::new(),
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

        // `std::future::ready` would store a `MutationError<R>`, whose `Send`
        // depends on `R::Field`; an `async fn` stores nothing.
        #[allow(clippy::unused_async_trait_impl)]
        async fn create<R: Resource>(
            &self,
            _payload: &R::CreatePayload,
        ) -> Result<R::Record, MutationError<R>> {
            Err(DataError::unsupported("create").into())
        }

        fn update<R: Resource>(
            &self,
            id: R::Id,
            _patch: &UpdatePatch<R>,
            previous: &R::Record,
        ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send {
            let outcome = self.dispatch("update", &format!("{id:?}"));
            let previous = previous.clone();
            async move { outcome.map(|()| previous).map_err(MutationError::from) }
        }

        fn delete<R: Resource>(
            &self,
            id: R::Id,
            _previous: &R::Record,
        ) -> impl Future<Output = Result<(), MutationError<R>>> + Send {
            let outcome = self.dispatch("delete", &format!("{id:?}"));
            async move { outcome.map_err(MutationError::from) }
        }

        #[allow(clippy::unused_async_trait_impl)]
        async fn create_many<R: Resource>(
            &self,
            _payloads: &[R::CreatePayload],
        ) -> Result<BulkResult<R, R::Record>, MutationError<R>> {
            Err(DataError::unsupported("create").into())
        }

        fn update_many<R: Resource>(
            &self,
            ids: &[R::Id],
            _patch: &UpdatePatch<R>,
        ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send {
            let outcomes: Vec<Result<(), DataError>> = ids
                .iter()
                .map(|id| self.dispatch("update", &format!("{id:?}")))
                .collect();
            async move {
                Ok(outcomes
                    .into_iter()
                    .map(|o| o.map_err(MutationError::from))
                    .collect())
            }
        }

        fn delete_many<R: Resource>(
            &self,
            ids: &[R::Id],
        ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send {
            let outcomes: Vec<Result<(), DataError>> = ids
                .iter()
                .map(|id| self.dispatch("delete", &format!("{id:?}")))
                .collect();
            async move {
                Ok(outcomes
                    .into_iter()
                    .map(|o| o.map_err(MutationError::from))
                    .collect())
            }
        }
    }

    #[test]
    fn update_many_without_native_bulk_dispatches_singular_updates_in_order() {
        let backend = LoopingBackend::default();
        let patch = UpdatePatch::<Contacts>::new()
            .with(ContactField::City, FilterValue::Text("Lima".into()));
        let result = block_on(backend.update_many::<Contacts>(&[3, 1, 2], &patch))
            .expect("nothing rejected up front");
        assert_eq!(
            *backend.dispatched.lock().expect("lock"),
            vec!["update:3", "update:1", "update:2"]
        );
        assert_eq!(
            result.ok.iter().map(|(i, ())| *i).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
        assert!(result.is_complete_success());
    }

    #[test]
    fn bulk_partial_failure_is_reported_per_item_without_overlap() {
        let backend = LoopingBackend {
            missing: vec!["2".into()],
            ..LoopingBackend::default()
        };
        let result = block_on(backend.delete_many::<Contacts>(&[1, 2, 3])).expect("dispatched");
        assert_eq!(
            result.ok.iter().map(|(i, ())| *i).collect::<Vec<_>>(),
            vec![0, 2]
        );
        assert_eq!(result.errors.len(), 1);
        assert!(matches!(
            result.errors[0],
            (1, MutationError::Data(DataError::NotFound))
        ));
        assert_eq!(result.len(), 3);
    }

    #[test]
    fn singular_update_returns_through_the_contract() {
        let backend = LoopingBackend::default();
        let previous: BTreeMap<String, String> = BTreeMap::new();
        let patch = UpdatePatch::<Contacts>::new();
        assert!(block_on(backend.update::<Contacts>(7, &patch, &previous)).is_ok());
        let list = block_on(backend.get_list::<Contacts>(GetListParams {
            query: crate::provider::Query::new(),
            window: Window::Cursor {
                after: None,
                len: 10,
            },
        }))
        .expect("ok");
        assert!(list.items.is_empty() && list.total.is_none());
        assert_eq!(
            backend.capabilities().pagination,
            PaginationMode::SequentialCursor
        );
    }

    #[test]
    fn feed_sink_delivers_and_subscription_unsubscribes_on_drop() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink_seen = Arc::clone(&seen);
        let sink = FeedSink::<Contacts>::new(move |event| {
            if let FeedEvent::Deleted(id) = event {
                sink_seen.lock().expect("lock").push(id);
            }
        });
        sink.clone().send(FeedEvent::Deleted(4));
        assert_eq!(*seen.lock().expect("lock"), vec![4]);

        let dropped = Arc::new(Mutex::new(false));
        let flag = Arc::clone(&dropped);
        drop(FeedSubscription::new(move || {
            *flag.lock().expect("lock") = true;
        }));
        assert!(*dropped.lock().expect("lock"));
    }
}
