//! The Provider contract (R1 / C1): Resource identity, the typed Query model,
//! and the error taxonomy. Normative shape: `tech-spec/contracts/provider.md`.

mod error;
mod query;
mod types;

pub use error::{BoxError, DataError, MutationError, OperationKind};
pub use query::{
    FilterClause, FilterOp, FilterValue, GetListParams, GetListResult, OpaqueCursor, Query,
    SortDir, Window,
};
pub use types::{FieldIdent, FieldSet, PatchEntry, Resource, UpdatePatch};
