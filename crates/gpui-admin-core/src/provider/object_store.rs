//! NORMATIVE CONTRACT — ObjectStore port (R10 / CAP-049).
//!
//! Independent of the data Provider by design: binary objects are
//! infrastructure beside the Backend, never inside it. Records hold
//! references produced here; committed Records never carry dangling
//! references (object-first dispatch ordering, PB-2).

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::error::BoxError;

/// Stable reference stored into Record Fields after successful upload.
/// `url` is populated when the implementation exposes one; `key` is always
/// the canonical storage address. Serialized form is what reference-as-text
/// degradation shows when no Object Store is configured.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ObjectRef {
    /// Canonical storage address.
    pub key: String,
    /// Public URL, set only when the implementation has a configured public
    /// base URL to derive it from. A pre-signed URL is never stored here.
    pub url: Option<String>,
}

/// Caller-supplied addressing hint (resource key + record id + field name);
/// implementations derive their final layout. Framework never assumes the
/// bucket/layout shape — that is implementation territory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjectKeyHint<'a> {
    /// Resource key of the owning Record.
    pub resource_key: &'a str,
    /// Identity of the owning Record, rendered as text.
    pub record_id: &'a str,
    /// Snapshot-canonical name of the owning Field.
    pub field_name: &'a str,
}

/// The only error currency crossing the R10 boundary.
#[derive(Debug, thiserror::Error)]
pub enum ObjectError {
    /// No Object Store is configured.
    #[error("no object store configured")]
    Unconfigured,
    /// The store denied the operation.
    #[error("forbidden by the object store")]
    Forbidden,
    /// The request did not reach the store or its response was lost.
    #[error("transport failure (retryable: {retryable})")]
    Transport {
        /// Whether repeating the request may succeed.
        retryable: bool,
        /// The underlying failure.
        #[source]
        source: BoxError,
    },
    /// Any other store-side failure.
    #[error("store failure")]
    Storage(#[source] BoxError),
}

/// Pluggable binary-object port. Implemented first-party against the
/// dominant de-facto object-storage API; Contributors may target anything.
///
/// Dispatch ordering contract (with R3): upload happens BEFORE the Record
/// mutation is sent. Uploads therefore begin only at dispatch (after the
/// Undo Window elapses), so revocation never leaves an uploaded object.
///
/// Cleanup depends on what is known about the Record write. On a definite
/// Record rejection, or when an upload fails before the Record mutation is
/// dispatched, the Mutation Coordinator calls `delete` best-effort. Cleanup
/// failures are logged to diagnostics (the orphan report) and are NOT surfaced
/// as mutation failures.
///
/// A lost Record acknowledgement is different: when the Record write was
/// dispatched but its outcome is unknown (including a transport failure after
/// dispatch where commit is not ruled out), the Backend may already have
/// committed. The Mutation Coordinator never deletes the uploaded objects until
/// authoritative reconciliation proves the write did not commit and cannot
/// still commit; otherwise it retains them and reports each as a possible
/// orphan by key. A dangling reference in a committed Record is worse than an
/// orphaned object.
pub trait ObjectStore: Send + Sync + 'static {
    /// Starts an upload immediately; the returned handle streams progress
    /// events while the transfer runs and is awaited for the final reference.
    fn put(&self, hint: &ObjectKeyHint<'_>, bytes: Arc<[u8]>, content_type: &str) -> UploadHandle;

    /// Fetch bytes for rendering (image previews). Views cache via the
    /// Replica-adjacent object cache; never block interaction on this (NFC-04).
    fn get(
        &self,
        reference: &ObjectRef,
    ) -> impl Future<Output = Result<Arc<[u8]>, ObjectError>> + Send;

    /// Best-effort delete. Used ONLY for cleanup of uncommitted uploads after
    /// a definite Record rejection or an upload failure before Record dispatch;
    /// never as a data-mutation path. An object whose Record write was
    /// dispatched but whose outcome is unknown (for example a transport failure
    /// after dispatch where commit is not ruled out) is retained and reported
    /// as a possible orphan by key until authoritative reconciliation proves
    /// the write did not commit and cannot still commit. Failures are logged,
    /// not propagated.
    fn delete(&self, reference: &ObjectRef)
    -> impl Future<Output = Result<(), ObjectError>> + Send;
}

/// Boxed transfer future driven by an [`UploadHandle`].
pub type UploadFuture =
    Pin<Box<dyn Future<Output = Result<(ObjectRef, UploadStats), ObjectError>> + Send>>;

/// Eager handle: progress observable while in flight; completion awaited.
/// Dropping the handle without awaiting `finish` cancels the upload by
/// dropping the transfer future; implementations perform their best-effort
/// abort there, and abort failures land in the orphan report.
pub struct UploadHandle {
    transfer: UploadFuture,
    progress: UploadProgress,
}

impl UploadHandle {
    /// Wraps an implementation's transfer future and the progress it reports into.
    #[must_use]
    pub fn new(transfer: UploadFuture, progress: UploadProgress) -> Self {
        Self { transfer, progress }
    }

    /// A handle that has already finished with `result`.
    #[must_use]
    pub fn ready(result: Result<(ObjectRef, UploadStats), ObjectError>) -> Self {
        let progress = match &result {
            Ok((_, stats)) => {
                let progress = UploadProgress::new(Some(stats.bytes));
                progress.report(stats.bytes);
                progress
            }
            Err(_) => UploadProgress::new(None),
        };
        Self::new(Box::pin(std::future::ready(result)), progress)
    }

    /// Awaits the final reference.
    pub async fn finish(self) -> Result<(ObjectRef, UploadStats), ObjectError> {
        self.transfer.await
    }

    /// Progress observer for R6 UX; cheap to clone and poll.
    #[must_use]
    pub fn observe(&self) -> UploadProgress {
        self.progress.clone()
    }
}

impl fmt::Debug for UploadHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UploadHandle")
            .field("progress", &self.progress)
            .finish_non_exhaustive()
    }
}

/// Shared progress of one upload: the implementation reports, views observe.
#[derive(Clone, Debug)]
pub struct UploadProgress {
    sent: Arc<AtomicU64>,
    total: Option<u64>,
}

impl UploadProgress {
    /// Progress of a transfer of `total` bytes (`None` when unknown).
    #[must_use]
    pub fn new(total: Option<u64>) -> Self {
        Self {
            sent: Arc::new(AtomicU64::new(0)),
            total,
        }
    }

    /// Records that `sent` bytes have been transferred so far.
    pub fn report(&self, sent: u64) {
        self.sent.store(sent, Ordering::Relaxed);
    }

    /// Bytes transferred so far.
    #[must_use]
    pub fn sent(&self) -> u64 {
        self.sent.load(Ordering::Relaxed)
    }

    /// Total bytes, when known.
    #[must_use]
    pub fn total(&self) -> Option<u64> {
        self.total
    }
}

/// Final statistics of a finished upload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UploadStats {
    /// Bytes transferred.
    pub bytes: u64,
    /// Wall-clock duration of the transfer.
    pub duration: std::time::Duration,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::test_support::poll_once;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MemoryStore {
        objects: Arc<Mutex<HashMap<String, Arc<[u8]>>>>,
    }

    impl ObjectStore for MemoryStore {
        fn put(
            &self,
            hint: &ObjectKeyHint<'_>,
            bytes: Arc<[u8]>,
            _content_type: &str,
        ) -> UploadHandle {
            let key = format!(
                "{}/{}/{}",
                hint.resource_key, hint.record_id, hint.field_name
            );
            let objects = Arc::clone(&self.objects);
            let len = bytes.len() as u64;
            let progress = UploadProgress::new(Some(len));
            let reporter = progress.clone();
            UploadHandle::new(
                Box::pin(async move {
                    objects
                        .lock()
                        .map_err(|_| ObjectError::Storage("poisoned".into()))?
                        .insert(key.clone(), bytes);
                    reporter.report(len);
                    Ok((
                        ObjectRef { key, url: None },
                        UploadStats {
                            bytes: len,
                            duration: std::time::Duration::ZERO,
                        },
                    ))
                }),
                progress,
            )
        }

        fn get(
            &self,
            reference: &ObjectRef,
        ) -> impl Future<Output = Result<Arc<[u8]>, ObjectError>> + Send {
            let found = self
                .objects
                .lock()
                .ok()
                .and_then(|o| o.get(&reference.key).cloned());
            std::future::ready(found.ok_or_else(|| ObjectError::Storage("missing".into())))
        }

        fn delete(
            &self,
            reference: &ObjectRef,
        ) -> impl Future<Output = Result<(), ObjectError>> + Send {
            if let Ok(mut o) = self.objects.lock() {
                o.remove(&reference.key);
            }
            std::future::ready(Ok(()))
        }
    }

    #[test]
    fn put_get_delete_round_trip_through_the_port() {
        let store = MemoryStore::default();
        let hint = ObjectKeyHint {
            resource_key: "contacts",
            record_id: "7",
            field_name: "avatar",
        };
        let handle = store.put(&hint, Arc::from(&b"png"[..]), "image/png");
        let progress = handle.observe();
        assert_eq!(progress.sent(), 0);
        let (reference, stats) = poll_once(handle.finish()).expect("ready").expect("ok");
        assert_eq!(reference.key, "contacts/7/avatar");
        assert_eq!(stats.bytes, 3);
        assert_eq!(progress.sent(), 3);
        assert_eq!(progress.total(), Some(3));

        let bytes = poll_once(store.get(&reference))
            .expect("ready")
            .expect("ok");
        assert_eq!(&*bytes, b"png");
        assert!(poll_once(store.delete(&reference)).expect("ready").is_ok());
        assert!(poll_once(store.get(&reference)).expect("ready").is_err());
    }

    #[test]
    fn dropping_an_unfinished_handle_cancels_the_upload() {
        let store = MemoryStore::default();
        let hint = ObjectKeyHint {
            resource_key: "contacts",
            record_id: "7",
            field_name: "avatar",
        };
        drop(store.put(&hint, Arc::from(&b"png"[..]), "image/png"));
        assert!(store.objects.lock().expect("lock").is_empty());
    }

    #[test]
    fn object_ref_serializes_as_reference_text() {
        let reference = ObjectRef {
            key: "k".into(),
            url: Some("https://x/k".into()),
        };
        let text = serde_json::to_string(&reference).expect("serialize");
        assert_eq!(text, r#"{"key":"k","url":"https://x/k"}"#);
    }
}
