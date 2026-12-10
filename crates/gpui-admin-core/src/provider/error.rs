//! Error taxonomy — the only error currency crossing crate boundaries.

use std::fmt;

use super::types::Resource;

/// Boxed source error carried by transport and provider failures.
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Read-error currency of the Provider contract.
#[derive(Debug, thiserror::Error)]
pub enum DataError {
    /// The session is missing or expired.
    #[error("not authenticated")]
    Unauthenticated,
    /// The Backend denied the operation.
    #[error("forbidden")]
    Forbidden,
    /// The addressed Record does not exist.
    #[error("not found")]
    NotFound,
    /// The Provider cannot express the Query or request.
    #[error("query not supported: {reason}")]
    UnsupportedQuery {
        /// Which part of the request is unsupported, and why.
        reason: String,
    },
    /// The request did not reach the Backend or its response was lost.
    #[error("transport failure (retryable: {retryable})")]
    Transport {
        /// Whether repeating the request may succeed.
        retryable: bool,
        /// The underlying failure.
        #[source]
        source: BoxError,
    },
    /// Any other Provider-side failure.
    #[error("provider failure")]
    Provider(#[source] BoxError),
}

/// Kind of operation a failure came from, for retry classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OperationKind {
    /// An idempotent read (`get_list`, `get_one`, `get_many`).
    Read,
    /// A mutation (`create`, `update`, `delete`, bulk forms).
    Mutation,
}

impl DataError {
    /// `UnsupportedQuery` with `reason`.
    pub fn unsupported(reason: impl Into<String>) -> Self {
        Self::UnsupportedQuery {
            reason: reason.into(),
        }
    }

    /// `Transport` wrapping `source`.
    pub fn transport(retryable: bool, source: impl Into<BoxError>) -> Self {
        Self::Transport {
            retryable,
            source: source.into(),
        }
    }

    /// `Provider` wrapping `source`.
    pub fn provider(source: impl Into<BoxError>) -> Self {
        Self::Provider(source.into())
    }

    /// Retry-policy helper: only reads are retried automatically, and only
    /// after a transport failure marked retryable. Mutations are never
    /// retried, because the Backend may have applied them.
    #[must_use]
    pub fn is_retryable(&self, kind: OperationKind) -> bool {
        matches!(
            (self, kind),
            (
                Self::Transport {
                    retryable: true,
                    ..
                },
                OperationKind::Read
            )
        )
    }
}

/// Mutation-error currency of the Provider contract.
#[derive(thiserror::Error)]
pub enum MutationError<R: Resource> {
    /// A read-taxonomy failure.
    #[error(transparent)]
    Data(#[from] DataError),
    /// Backend validation — routed onto the exact Fields (CAP-305).
    #[error("validation failed")]
    Validation(Vec<(R::Field, String)>),
    /// ConditionalUpdate capability precondition failed (ADR-009).
    #[error("conflict: record changed on the Backend")]
    Conflict,
}

impl<R: Resource> MutationError<R> {
    /// Retry-policy helper: mutations are never retried automatically.
    #[must_use]
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Data(err) => err.is_retryable(OperationKind::Mutation),
            Self::Validation(_) | Self::Conflict => false,
        }
    }
}

impl<R: Resource> fmt::Debug for MutationError<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Data(err) => f.debug_tuple("Data").field(err).finish(),
            Self::Validation(entries) => f.debug_tuple("Validation").field(entries).finish(),
            Self::Conflict => f.write_str("Conflict"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::types::tests::{ContactField, Contacts};

    #[test]
    fn validation_entries_yield_typed_fields_and_messages() {
        let err: MutationError<Contacts> = MutationError::Validation(vec![
            (ContactField::Email, "must contain @".to_owned()),
            (ContactField::Phone, "too short".to_owned()),
        ]);
        let MutationError::Validation(entries) = &err else {
            panic!("expected Validation, got {err:?}");
        };
        let fields: Vec<ContactField> = entries.iter().map(|(f, _)| *f).collect();
        assert_eq!(fields, vec![ContactField::Email, ContactField::Phone]);
        assert_eq!(entries[0].1, "must contain @");
        assert_eq!(entries[1].1, "too short");
        assert_eq!(err.to_string(), "validation failed");
    }

    #[test]
    fn retryable_transport_retries_reads_not_mutations() {
        let err = DataError::transport(true, "connection reset");
        assert!(err.is_retryable(OperationKind::Read));
        assert!(!err.is_retryable(OperationKind::Mutation));
        let mutation: MutationError<Contacts> = err.into();
        assert!(!mutation.is_retryable());

        let fatal = DataError::transport(false, "tls handshake");
        assert!(!fatal.is_retryable(OperationKind::Read));
        assert!(!DataError::NotFound.is_retryable(OperationKind::Read));
    }

    #[test]
    fn taxonomy_messages_and_sources() {
        use std::error::Error as _;
        let err = DataError::provider("boom");
        assert_eq!(err.to_string(), "provider failure");
        assert_eq!(
            err.source().map(ToString::to_string).as_deref(),
            Some("boom")
        );
        assert_eq!(
            DataError::unsupported("op Contains on Balance").to_string(),
            "query not supported: op Contains on Balance"
        );
        let wrapped: MutationError<Contacts> = DataError::Forbidden.into();
        assert_eq!(wrapped.to_string(), "forbidden");
    }
}
