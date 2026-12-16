//! The Provider contract (R1 / C1): Resource identity, the typed Query model,
//! the error taxonomy, the `DataProvider` and `AuthProvider` traits, the
//! Capability declaration, the independent `ObjectStore` port, Provider Binding
//! connectivity state, plus the shared dedicated runtime and redacting secret
//! support used by first-party implementations. Normative shape:
//! `tech-spec/contracts/provider.md`, `object_store.md`, and `connectivity.md`.

mod auth;
mod capabilities;
pub mod connectivity;
mod error;
mod http;
mod object_store;
mod query;
mod runtime;
mod secret;
mod traits;
mod types;

pub use auth::{
    AuthProvider, Credentials, FieldPermissionMask, Identity, NoAuth, PermissionHints,
    ResourcePermissions,
};
pub use capabilities::{Capabilities, PaginationMode};
pub use connectivity::{
    ConnectivityClock, ConnectivityConfig, ConnectivityMachine, ConnectivityOutcome,
    ConnectivityProbe, ConnectivityState, ConnectivitySubscription, ConnectivityTransition,
    ManualConnectivityClock, MonotonicConnectivityClock, ProviderGateway,
    UnreachableConnectivityError,
};
pub use error::{BoxError, DataError, MutationError, OperationKind};
pub use http::{
    DEFAULT_CONNECT_TIMEOUT, DEFAULT_REQUEST_TIMEOUT, HttpClientBuildError, REDACTED,
    ReqwestHttpClient, ReqwestHttpClientConfig, classify_reqwest_error, into_data_error,
    is_secret_header, redact_header_value, redact_uri,
};
pub use object_store::{
    ObjectError, ObjectKeyHint, ObjectRef, ObjectStore, UploadFuture, UploadHandle, UploadProgress,
    UploadStats,
};
pub use query::{
    DriftedRow, FilterClause, FilterOp, FilterValue, GetListParams, GetListResult, OpaqueCursor,
    Query, SortDir, Window,
};
pub use runtime::{DEFAULT_SHUTDOWN_TIMEOUT, DedicatedRuntime, DedicatedRuntimeConfig};
pub use secret::Secret;
pub use traits::{BulkResult, DataProvider, FeedEvent, FeedSink, FeedSubscription, SyncProvider};
pub use types::{FieldIdent, FieldSet, PatchEntry, Resource, UpdatePatch};

/// Minimal runtime-free future drivers for unit tests.
#[cfg(test)]
mod test_support {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    /// Polls `future` once; `None` if it is not ready.
    pub(crate) fn poll_once<F: Future>(future: F) -> Option<F::Output> {
        let mut future = pin!(future);
        match future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(output) => Some(output),
            Poll::Pending => None,
        }
    }

    /// Polls `future` to completion with a no-op waker.
    pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
                return output;
            }
            std::thread::yield_now();
        }
    }
}
