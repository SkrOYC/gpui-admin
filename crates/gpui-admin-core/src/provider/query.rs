//! The typed Query model, windows, and list results.

use std::fmt;

use super::types::Resource;

/// Closed comparison operator set. Providers translate best-effort and MUST
/// reject unsupported operators loudly (`DataError::UnsupportedQuery`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterOp {
    /// Equal to the value.
    Eq,
    /// Not equal to the value.
    Neq,
    /// Member of the value's `List`.
    In,
    /// Greater than the value.
    Gt,
    /// Greater than or equal to the value.
    Gte,
    /// Less than the value.
    Lt,
    /// Less than or equal to the value.
    Lte,
    /// Text contains the value.
    Contains,
    /// The Field is null; the value is ignored.
    IsNull,
    /// The Field is not null; the value is ignored.
    IsNotNull,
}

/// One typed predicate over a Field.
pub struct FilterClause<R: Resource> {
    /// The Field the predicate reads.
    pub field: <R as Resource>::Field,
    /// The comparison operator.
    pub op: FilterOp,
    /// Typed scalar/list; serialization dialect is Provider-owned.
    pub value: FilterValue,
}

impl<R: Resource> Clone for FilterClause<R> {
    fn clone(&self) -> Self {
        Self {
            field: self.field,
            op: self.op,
            value: self.value.clone(),
        }
    }
}

impl<R: Resource> fmt::Debug for FilterClause<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilterClause")
            .field("field", &self.field)
            .field("op", &self.op)
            .field("value", &self.value)
            .finish()
    }
}

/// Typed scalar or list value used by filters and update patches.
///
/// Exact-decimal scalars exist because money corrupted through binary floats
/// is a correctness failure (CAP-027); temporal kinds are distinct so
/// rendering can be type-faithful (CAP-011): naive values render verbatim,
/// aware instants convert only at display.
#[derive(Clone, Debug, PartialEq)]
pub enum FilterValue {
    /// SQL-style null (a patch value clearing a Field).
    Null,
    /// Boolean.
    Bool(bool),
    /// 32-bit integer.
    I32(i32),
    /// 64-bit integer.
    I64(i64),
    /// Binary float. Never used for exact decimals.
    F64(f64),
    /// Exact decimal, never routed through `F64`.
    Decimal(rust_decimal::Decimal),
    /// Text.
    Text(String),
    /// Calendar date.
    Date(time::Date),
    /// Wall-clock time of day.
    Time(time::Time),
    /// Timestamp without a time zone, rendered verbatim.
    TimestampNaive(time::PrimitiveDateTime),
    /// Timestamp with an offset; converted only at display.
    TimestampAware(time::OffsetDateTime),
    /// UUID.
    Uuid(uuid::Uuid),
    /// List of values (for `FilterOp::In`).
    List(Vec<FilterValue>),
}

/// Sort direction. Null values sort largest under either direction: last when
/// ascending and first when descending.
///
/// # Compatibility Policy §3 migration
///
/// X3 pins this null ordering. Providers that previously placed nulls first
/// when ascending must reverse that placement when upgrading; non-null
/// relative ordering is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortDir {
    /// Ascending, with nulls last.
    Asc,
    /// Descending, with nulls first.
    Desc,
}

/// A typed Query over a Resource.
pub struct Query<R: Resource> {
    /// AND-composed typed predicates.
    pub filters: Vec<FilterClause<R>>,
    /// Free-text Search (distinct from Filters; CAP-008). Provider-supported only.
    pub search: Option<String>,
    /// Sort keys, most significant first.
    pub sort: Vec<(R::Field, SortDir)>,
    /// Per-Provider extension escape hatch (opaque to core; keys documented by the Provider).
    pub extension: Option<serde_json::Value>,
}

impl<R: Resource> Query<R> {
    /// The unfiltered, unsorted Query.
    #[must_use]
    pub fn new() -> Self {
        Self {
            filters: Vec::new(),
            search: None,
            sort: Vec::new(),
            extension: None,
        }
    }

    /// Adds an AND-composed predicate.
    #[must_use]
    pub fn filter(mut self, field: R::Field, op: FilterOp, value: FilterValue) -> Self {
        self.filters.push(FilterClause { field, op, value });
        self
    }

    /// Sets the free-text Search.
    #[must_use]
    pub fn search(mut self, text: impl Into<String>) -> Self {
        self.search = Some(text.into());
        self
    }

    /// Appends a sort key.
    #[must_use]
    pub fn sort_by(mut self, field: R::Field, dir: SortDir) -> Self {
        self.sort.push((field, dir));
        self
    }
}

impl<R: Resource> Default for Query<R> {
    fn default() -> Self {
        Self::new()
    }
}

impl<R: Resource> Clone for Query<R> {
    fn clone(&self) -> Self {
        Self {
            filters: self.filters.clone(),
            search: self.search.clone(),
            sort: self.sort.clone(),
            extension: self.extension.clone(),
        }
    }
}

impl<R: Resource> fmt::Debug for Query<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Query")
            .field("filters", &self.filters)
            .field("search", &self.search)
            .field("sort", &self.sort)
            .field("extension", &self.extension)
            .finish()
    }
}

/// Requested slice, shaped by the declared pagination Capability (ADR-006).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Window {
    /// RandomAccess capability: absolute row range.
    Range {
        /// First row, zero-based.
        offset: usize,
        /// Maximum number of rows.
        len: usize,
    },
    /// SequentialCursor capability: continue from an opaque cursor (None = start).
    Cursor {
        /// Continue after this cursor; `None` starts at the first row.
        after: Option<OpaqueCursor>,
        /// Maximum number of rows.
        len: usize,
    },
}

impl Window {
    /// Maximum number of rows requested.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Range { len, .. } | Self::Cursor { len, .. } => *len,
        }
    }

    /// Whether the window requests no rows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Provider-issued continuation token; opaque bytes to core.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct OpaqueCursor(pub Box<[u8]>);

/// Parameters of a `get_list` call.
pub struct GetListParams<R: Resource> {
    /// What to read.
    pub query: Query<R>,
    /// Which slice to read.
    pub window: Window,
}

impl<R: Resource> Clone for GetListParams<R> {
    fn clone(&self) -> Self {
        Self {
            query: self.query.clone(),
            window: self.window.clone(),
        }
    }
}

impl<R: Resource> fmt::Debug for GetListParams<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GetListParams")
            .field("query", &self.query)
            .field("window", &self.window)
            .finish()
    }
}

/// A row a Provider fetched for a window but could not decode into
/// `R::Record` (X3). The row degrades only its own position; it never fails
/// the window.
pub struct DriftedRow<R: Resource> {
    /// Zero-based position within the returned window, counting both
    /// decodable rows and drifted rows.
    pub position: usize,
    /// The row identity when that part still decoded.
    pub id: Option<R::Id>,
    /// The Snapshot-canonical name of the Field implicated by the decode
    /// failure, when the Provider can attribute it.
    pub field: Option<&'static str>,
    /// Human-readable decode failure detail safe to show to an Operator.
    pub message: String,
}

impl<R: Resource> Clone for DriftedRow<R> {
    fn clone(&self) -> Self {
        Self {
            position: self.position,
            id: self.id.clone(),
            field: self.field,
            message: self.message.clone(),
        }
    }
}

impl<R: Resource> PartialEq for DriftedRow<R> {
    fn eq(&self, other: &Self) -> bool {
        self.position == other.position
            && self.id == other.id
            && self.field == other.field
            && self.message == other.message
    }
}

impl<R: Resource> Eq for DriftedRow<R> {}

impl<R: Resource> fmt::Debug for DriftedRow<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DriftedRow")
            .field("position", &self.position)
            .field("id", &self.id)
            .field("field", &self.field)
            .field("message", &self.message)
            .finish()
    }
}

/// Result of a `get_list` call.
pub struct GetListResult<R: Resource> {
    /// Decodable rows of the window, in Query order. Rows listed in `drifted`
    /// are omitted here without shifting their siblings' window positions.
    pub items: Vec<R::Record>,
    /// None on Backends that cannot count (SequentialCursor without Counting).
    pub total: Option<usize>,
    /// Present iff the Provider declared SequentialCursor.
    pub next: Option<OpaqueCursor>,
    /// Rows the Provider fetched but could not decode. Empty when every row
    /// in the window decoded.
    ///
    /// # Compatibility Policy §3 migration
    ///
    /// X3 adds this field as the paired drifted-row contract change. Existing
    /// Providers that either decode every row or fail a whole window must add
    /// `drifted: Vec::new()` to struct literals when upgrading; Providers that
    /// decode row-wise should instead report each undecodable row here with its
    /// window-relative position, optional id, optional Field name, and message.
    pub drifted: Vec<DriftedRow<R>>,
}

impl<R: Resource> Clone for GetListResult<R> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            total: self.total,
            next: self.next.clone(),
            drifted: self.drifted.clone(),
        }
    }
}

impl<R: Resource> fmt::Debug for GetListResult<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GetListResult")
            .field("items_len", &self.items.len())
            .field("total", &self.total)
            .field("next", &self.next)
            .field("drifted", &self.drifted)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::types::tests::{ContactField, Contacts};

    #[test]
    fn query_builder_keeps_search_distinct_from_filters() {
        let q = Query::<Contacts>::new()
            .filter(
                ContactField::City,
                FilterOp::Eq,
                FilterValue::Text("Lima".into()),
            )
            .search("ana")
            .sort_by(ContactField::Name, SortDir::Asc);
        assert_eq!(q.filters.len(), 1);
        assert_eq!(q.filters[0].field, ContactField::City);
        assert_eq!(q.search.as_deref(), Some("ana"));
        assert_eq!(q.sort, vec![(ContactField::Name, SortDir::Asc)]);
        assert!(q.extension.is_none());
    }

    #[test]
    fn decimal_values_stay_exact() {
        let exact = rust_decimal::Decimal::new(1, 1) + rust_decimal::Decimal::new(2, 1);
        assert_eq!(
            FilterValue::Decimal(exact),
            FilterValue::Decimal(rust_decimal::Decimal::new(3, 1))
        );
    }

    #[test]
    fn window_len_reads_both_shapes() {
        assert_eq!(Window::Range { offset: 5, len: 3 }.len(), 3);
        let cursor = Window::Cursor {
            after: Some(OpaqueCursor(vec![1, 2].into_boxed_slice())),
            len: 0,
        };
        assert!(cursor.is_empty());
    }
}
