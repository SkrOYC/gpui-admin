//! A full in-memory `DataProvider`: every Capability toggleable, deterministic
//! scripted latency, failures and change-feed events, loop-fallback bulk
//! forms, and configurable permission hints. The test double for later epics.

use std::any::Any;
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::task::{Context, Poll};

use gpui_admin_core::provider::{
    AuthProvider, BulkResult, Capabilities, Credentials, DataError, DataProvider, DriftedRow,
    FeedEvent, FeedSink, FeedSubscription, FieldIdent, FilterClause, FilterOp, FilterValue,
    GetListParams, GetListResult, Identity, MutationError, OpaqueCursor, PaginationMode,
    PermissionHints, Query, Resource, SortDir, SyncProvider, UpdatePatch, Window,
};

use crate::fixture::{WidgetField, Widgets};
use crate::suite::DriftedRowScript;

/// Per-Field validation messages.
pub type FieldErrors<R> = Vec<(<R as Resource>::Field, String)>;

/// Builds a Record from the next sequence number and a payload.
pub type CreateRecord<R> =
    fn(u64, &<R as Resource>::CreatePayload) -> Result<<R as Resource>::Record, FieldErrors<R>>;

/// Writes one Field of a Record; `Err` is the validation message.
pub type SetField<R> =
    fn(&mut <R as Resource>::Record, <R as Resource>::Field, &FilterValue) -> Result<(), String>;

type Subscribers = Vec<(u64, Box<dyn Any + Send>)>;

/// How a Resource's Records are built, read and written by the mock.
pub struct MockResource<R: Resource> {
    /// Every Field of the Resource.
    pub fields: fn() -> &'static [R::Field],
    /// Identity of a stored Record.
    pub id_of: fn(&R::Record) -> R::Id,
    /// Builds a Record from a payload and the next sequence number; `Err`
    /// carries per-Field validation messages.
    pub create: CreateRecord<R>,
    /// Reads one Field as a typed value (`FilterValue::Null` when absent).
    pub get: fn(&R::Record, R::Field) -> FilterValue,
    /// Writes one Field; `Err` is the validation message for that Field.
    pub set: SetField<R>,
}

impl<R: Resource> Clone for MockResource<R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R: Resource> Copy for MockResource<R> {}

impl<R: Resource> fmt::Debug for MockResource<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MockResource")
            .field("resource", &R::KEY)
            .field("fields", &(self.fields)())
            .finish_non_exhaustive()
    }
}

/// The mock binding of the conformance fixture [`Widgets`]. An empty name
/// is rejected as a validation failure on [`WidgetField::Name`].
#[must_use]
pub fn widgets() -> MockResource<Widgets> {
    MockResource {
        fields: || &WidgetField::ALL,
        id_of: |record| record.0,
        create: |id, (name, rank, note)| {
            if name.is_empty() {
                Err(vec![(WidgetField::Name, "must not be empty".to_owned())])
            } else {
                Ok((id, name.clone(), *rank, note.clone()))
            }
        },
        get: |record, field| match field {
            WidgetField::Id => FilterValue::I64(i64::try_from(record.0).unwrap_or(i64::MAX)),
            WidgetField::Name => FilterValue::Text(record.1.clone()),
            WidgetField::Rank => FilterValue::I64(record.2),
            WidgetField::Note => record
                .3
                .clone()
                .map_or(FilterValue::Null, FilterValue::Text),
        },
        set: |record, field, value| match (field, value) {
            (WidgetField::Id, _) => Err("read-only".to_owned()),
            (WidgetField::Name, FilterValue::Text(text)) if text.is_empty() => {
                Err("must not be empty".to_owned())
            }
            (WidgetField::Name, FilterValue::Text(text)) => {
                record.1.clone_from(text);
                Ok(())
            }
            (WidgetField::Rank, FilterValue::I64(rank)) => {
                record.2 = *rank;
                Ok(())
            }
            (WidgetField::Rank, FilterValue::I32(rank)) => {
                record.2 = i64::from(*rank);
                Ok(())
            }
            (WidgetField::Note, FilterValue::Text(text)) => {
                record.3 = Some(text.clone());
                Ok(())
            }
            (WidgetField::Note, FilterValue::Null) => {
                record.3 = None;
                Ok(())
            }
            (field, value) => Err(format!("unexpected value {value:?} for {field:?}")),
        },
    }
}

/// How `update` applies a patch (ADR-009).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UpdateDialect {
    /// PATCH: apply the sparse patch to the stored Record.
    #[default]
    Patch,
    /// PUT: replace the stored Record with `previous + patch`.
    Put,
}

/// A mock operation, for call logs and scripted failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MockOp {
    /// `get_list`.
    GetList,
    /// `get_one`.
    GetOne,
    /// `get_many`.
    GetMany,
    /// `create` (also each item of `create_many`).
    Create,
    /// `update` (also each item of `update_many`).
    Update,
    /// `delete` (also each item of `delete_many`).
    Delete,
    /// `create_many`.
    CreateMany,
    /// `update_many`.
    UpdateMany,
    /// `delete_many`.
    DeleteMany,
    /// `SyncProvider::subscribe`.
    Subscribe,
}

/// A scripted failure, returned by the next matching operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MockFailure {
    /// `DataError::Unauthenticated`.
    Unauthenticated,
    /// `DataError::Forbidden`.
    Forbidden,
    /// `DataError::NotFound`.
    NotFound,
    /// `DataError::Transport`.
    Transport {
        /// Whether the failure is marked retryable.
        retryable: bool,
    },
    /// `DataError::Provider` with this message.
    Provider(String),
    /// `MutationError::Conflict` (a read reports it as `DataError::Provider`).
    Conflict,
}

impl MockFailure {
    fn into_data(self) -> DataError {
        match self {
            Self::Unauthenticated => DataError::Unauthenticated,
            Self::Forbidden => DataError::Forbidden,
            Self::NotFound => DataError::NotFound,
            Self::Transport { retryable } => {
                DataError::transport(retryable, "scripted transport failure")
            }
            Self::Provider(message) => DataError::provider(message),
            Self::Conflict => DataError::provider("scripted conflict on a read"),
        }
    }

    fn into_mutation<R: Resource>(self) -> MutationError<R> {
        match self {
            Self::Conflict => MutationError::Conflict,
            other => MutationError::Data(other.into_data()),
        }
    }
}

/// One dispatched operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockCall {
    /// The operation.
    pub op: MockOp,
    /// The Resource key.
    pub resource: &'static str,
    /// The addressed identity, rendered with `Debug`, when there is one.
    pub id: Option<String>,
}

struct Table<R: Resource> {
    binding: MockResource<R>,
    rows: Vec<R::Record>,
    next_seq: u64,
}

struct ScriptedDrift<R: Resource> {
    position: usize,
    id: Option<R::Id>,
    field: Option<&'static str>,
    message: String,
}

impl<R: Resource> Table<R> {
    fn position(&self, id: &R::Id) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| (self.binding.id_of)(row) == *id)
    }

    fn same(&self, a: &R::Record, b: &R::Record) -> bool {
        (self.binding.fields)()
            .iter()
            .all(|f| (self.binding.get)(a, *f) == (self.binding.get)(b, *f))
    }

    fn apply(
        &self,
        mut base: R::Record,
        patch: &UpdatePatch<R>,
    ) -> Result<R::Record, MutationError<R>> {
        let mut invalid = Vec::new();
        for field in (self.binding.fields)() {
            if let Some(value) = patch.get(*field)
                && let Err(message) = (self.binding.set)(&mut base, *field, value)
            {
                invalid.push((*field, message));
            }
        }
        if invalid.is_empty() {
            Ok(base)
        } else {
            Err(MutationError::Validation(invalid))
        }
    }
}

#[derive(Default)]
struct State {
    tables: HashMap<&'static str, Box<dyn Any + Send>>,
    failures: VecDeque<(MockOp, MockFailure)>,
    drifted_rows: HashMap<&'static str, VecDeque<Box<dyn Any + Send>>>,
    calls: Vec<MockCall>,
    subscribers: HashMap<&'static str, Subscribers>,
    next_token: u64,
}

impl State {
    fn table<R: Resource>(&mut self) -> Result<&mut Table<R>, DataError> {
        self.tables
            .get_mut(R::KEY)
            .and_then(|table| table.downcast_mut::<Table<R>>())
            .ok_or_else(|| {
                DataError::provider(format!(
                    "resource `{}` is not registered with the mock",
                    R::KEY
                ))
            })
    }

    fn take_drifted_row<R: Resource>(&mut self) -> Option<ScriptedDrift<R>> {
        self.drifted_rows
            .get_mut(R::KEY)?
            .pop_front()?
            .downcast::<ScriptedDrift<R>>()
            .ok()
            .map(|row| *row)
    }

    fn begin<R: Resource>(&mut self, op: MockOp, id: Option<&R::Id>) -> Result<(), MockFailure> {
        self.calls.push(MockCall {
            op,
            resource: R::KEY,
            id: id.map(|id| format!("{id:?}")),
        });
        match self
            .failures
            .iter()
            .position(|(scripted, _)| *scripted == op)
        {
            Some(index) => Err(self
                .failures
                .remove(index)
                .map_or(MockFailure::NotFound, |(_, failure)| failure)),
            None => Ok(()),
        }
    }
}

/// In-memory `DataProvider`, `SyncProvider` and `AuthProvider`.
///
/// Bulk forms loop the singular operations (each item is logged as its own
/// singular call). With `change_feed` declared, every committed mutation
/// emits a feed event to subscribers. Scripted latency makes every future
/// return `Pending` (waking itself) a fixed number of times before resolving.
/// Reads compute their result when called; mutations commit when awaited.
#[derive(Clone)]
pub struct MockProvider {
    capabilities: Capabilities,
    dialect: UpdateDialect,
    bulk_requires_preconditions: bool,
    latency_polls: u32,
    hints: PermissionHints,
    state: Arc<Mutex<State>>,
}

impl MockProvider {
    /// An empty mock declaring `capabilities`.
    #[must_use]
    pub fn new(capabilities: Capabilities) -> Self {
        Self {
            capabilities,
            dialect: UpdateDialect::default(),
            bulk_requires_preconditions: false,
            latency_polls: 0,
            hints: PermissionHints::default(),
            state: Arc::default(),
        }
    }

    /// A mock declaring `capabilities` with the conformance fixture registered.
    #[must_use]
    pub fn conformance(capabilities: Capabilities) -> Self {
        Self::new(capabilities).with_resource(widgets())
    }

    /// Registers a Resource, replacing any earlier registration and its rows.
    #[must_use]
    pub fn with_resource<R: Resource>(self, binding: MockResource<R>) -> Self {
        if let Ok(mut state) = self.state.lock() {
            state.tables.insert(
                R::KEY,
                Box::new(Table::<R> {
                    binding,
                    rows: Vec::new(),
                    next_seq: 1,
                }),
            );
        }
        self
    }

    /// Sets the update dialect.
    #[must_use]
    pub fn with_dialect(mut self, dialect: UpdateDialect) -> Self {
        self.dialect = dialect;
        self
    }

    /// When `true` and `conditional_update` is declared, bulk updates and
    /// deletes fail fast with `UnsupportedQuery` before touching any Record.
    #[must_use]
    pub fn with_bulk_preconditions(mut self, required: bool) -> Self {
        self.bulk_requires_preconditions = required;
        self
    }

    /// Every future returns `Pending` `polls` times before resolving.
    #[must_use]
    pub fn with_latency(mut self, polls: u32) -> Self {
        self.latency_polls = polls;
        self
    }

    /// The permission hints `AuthProvider::permission_hints` returns.
    #[must_use]
    pub fn with_permission_hints(mut self, hints: PermissionHints) -> Self {
        self.hints = hints;
        self
    }

    /// The next `op` (for any Resource) fails with `failure`.
    pub fn script_failure(&self, op: MockOp, failure: MockFailure) {
        if let Ok(mut state) = self.state.lock() {
            state.failures.push_back((op, failure));
        }
    }

    /// Makes the next `get_list` of `R` treat the row at `position` in the
    /// filtered, searched, and sorted result (before pagination) as
    /// undecodable. That row is omitted from `items` and reported in `drifted`
    /// at its window-relative position; the stored row itself is unchanged.
    ///
    /// `id` and `field` model the parts of the row the Provider could still
    /// decode or attribute. The script is consumed by the next `get_list` of
    /// `R`, including a window that does not cover `position`.
    pub fn script_undecodable_row<R: Resource>(
        &self,
        position: usize,
        id: Option<R::Id>,
        field: Option<R::Field>,
        message: impl Into<String>,
    ) {
        if let Ok(mut state) = self.state.lock() {
            state
                .drifted_rows
                .entry(R::KEY)
                .or_default()
                .push_back(Box::new(ScriptedDrift::<R> {
                    position,
                    id,
                    field: field.map(FieldIdent::name),
                    message: message.into(),
                }));
        }
    }

    /// Every dispatched operation, in order.
    #[must_use]
    pub fn calls(&self) -> Vec<MockCall> {
        match self.state.lock() {
            Ok(state) => state.calls.clone(),
            Err(_) => Vec::new(),
        }
    }

    /// Snapshot of the stored Records of `R`, in insertion order.
    #[must_use]
    pub fn records<R: Resource>(&self) -> Vec<R::Record> {
        self.state
            .lock()
            .ok()
            .and_then(|mut s| s.table::<R>().ok().map(|t| t.rows.clone()))
            .unwrap_or_default()
    }

    /// Stores `record` directly (replacing any Record with its identity),
    /// bypassing validation and the call log.
    ///
    /// # Errors
    /// When `R` is not registered.
    pub fn insert<R: Resource>(&self, record: R::Record) -> Result<(), DataError> {
        let mut state = self.lock()?;
        let table = state.table::<R>()?;
        match table.position(&(table.binding.id_of)(&record)) {
            Some(pos) => table.rows[pos] = record,
            None => table.rows.push(record),
        }
        Ok(())
    }

    /// Delivers `event` to every subscriber of `R` (scripted feed injection).
    pub fn emit<R: Resource>(&self, event: &FeedEvent<R>) {
        let sinks: Vec<FeedSink<R>> = match self.state.lock() {
            Ok(state) => state
                .subscribers
                .get(R::KEY)
                .into_iter()
                .flatten()
                .filter_map(|(_, sink)| sink.downcast_ref::<FeedSink<R>>().cloned())
                .collect(),
            Err(_) => Vec::new(),
        };
        for sink in sinks {
            sink.send(event.clone());
        }
    }

    /// Delivers a slice of `events` to every subscriber of `R` in order
    /// (for scripted duplicate or out-of-order feed testing).
    pub fn emit_batch<R: Resource>(&self, events: &[FeedEvent<R>]) {
        for event in events {
            self.emit(event);
        }
    }

    /// Number of active change-feed subscribers registered for `R`.
    #[must_use]
    pub fn subscriber_count<R: Resource>(&self) -> usize {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.subscribers.get(R::KEY).map(Vec::len))
            .unwrap_or(0)
    }

    /// Simulates a change-feed interruption by dropping all active subscriber
    /// sinks for `R`, returning how many were disconnected.
    pub fn disconnect_feed<R: Resource>(&self) -> usize {
        self.state
            .lock()
            .ok()
            .and_then(|mut state| state.subscribers.remove(R::KEY).map(|subs| subs.len()))
            .unwrap_or(0)
    }

    fn lock(&self) -> Result<MutexGuard<'_, State>, DataError> {
        self.state
            .lock()
            .map_err(|_| DataError::provider("mock state poisoned"))
    }

    fn delay(&self) -> Latency {
        Latency(self.latency_polls)
    }

    fn committed<R: Resource>(&self, event: &FeedEvent<R>) {
        if self.capabilities.change_feed {
            self.emit(event);
        }
    }

    fn list_now<R: Resource>(
        &self,
        params: &GetListParams<R>,
    ) -> Result<GetListResult<R>, DataError> {
        let mut state = self.lock()?;
        state
            .begin::<R>(MockOp::GetList, None)
            .map_err(MockFailure::into_data)?;
        if params.query.search.is_some() && !self.capabilities.search {
            return Err(DataError::unsupported("free-text search is not declared"));
        }
        let mut scripted = state.take_drifted_row::<R>();
        let table = state.table::<R>()?;
        let rows = matching(table, &params.query)?;
        let total = self.capabilities.counting.then_some(rows.len());
        let (start, len, next) = match (&params.window, self.capabilities.pagination) {
            (Window::Range { offset, len }, PaginationMode::RandomAccess) => (*offset, *len, None),
            (Window::Cursor { after, len }, PaginationMode::SequentialCursor) => {
                let start = after.as_ref().map_or(Ok(0), decode_cursor)?;
                let end = start.saturating_add(*len);
                let next = (end < rows.len()).then(|| encode_cursor(end));
                (start, *len, next)
            }
            (window, mode) => {
                return Err(DataError::unsupported(format!(
                    "{window:?} under {mode:?} pagination"
                )));
            }
        };
        let mut items = Vec::new();
        let mut drifted = Vec::new();
        for (absolute, row) in rows.into_iter().enumerate().skip(start).take(len) {
            if scripted
                .as_ref()
                .is_some_and(|script| script.position == absolute)
            {
                if let Some(script) = scripted.take() {
                    drifted.push(DriftedRow {
                        position: absolute.saturating_sub(start),
                        id: script.id,
                        field: script.field,
                        message: script.message,
                    });
                }
            } else {
                items.push(row);
            }
        }
        Ok(GetListResult {
            items,
            total,
            next,
            drifted,
        })
    }

    fn get_one_now<R: Resource>(&self, id: &R::Id) -> Result<R::Record, DataError> {
        let mut state = self.lock()?;
        state
            .begin::<R>(MockOp::GetOne, Some(id))
            .map_err(MockFailure::into_data)?;
        let table = state.table::<R>()?;
        let pos = table.position(id).ok_or(DataError::NotFound)?;
        Ok(table.rows[pos].clone())
    }

    fn get_many_now<R: Resource>(&self, ids: &[R::Id]) -> Result<Vec<R::Record>, DataError> {
        let mut state = self.lock()?;
        state
            .begin::<R>(MockOp::GetMany, None)
            .map_err(MockFailure::into_data)?;
        let table = state.table::<R>()?;
        Ok(ids
            .iter()
            .filter_map(|id| table.position(id).map(|pos| table.rows[pos].clone()))
            .collect())
    }

    fn create_now<R: Resource>(
        &self,
        payload: &R::CreatePayload,
    ) -> Result<R::Record, MutationError<R>> {
        let record = {
            let mut state = self.lock()?;
            state
                .begin::<R>(MockOp::Create, None)
                .map_err(MockFailure::into_mutation)?;
            let table = state.table::<R>()?;
            let record = loop {
                let candidate = (table.binding.create)(table.next_seq, payload)
                    .map_err(MutationError::Validation)?;
                table.next_seq += 1;
                if table.position(&(table.binding.id_of)(&candidate)).is_none() {
                    break candidate;
                }
            };
            table.rows.push(record.clone());
            record
        };
        self.committed::<R>(&FeedEvent::Upserted(record.clone()));
        Ok(record)
    }

    fn update_now<R: Resource>(
        &self,
        id: &R::Id,
        patch: &UpdatePatch<R>,
        previous: Option<&R::Record>,
    ) -> Result<R::Record, MutationError<R>> {
        let record = {
            let mut state = self.lock()?;
            state
                .begin::<R>(MockOp::Update, Some(id))
                .map_err(MockFailure::into_mutation)?;
            let table = state.table::<R>()?;
            let pos = table.position(id).ok_or(DataError::NotFound)?;
            if let Some(previous) = previous
                && self.capabilities.conditional_update
                && !table.same(&table.rows[pos], previous)
            {
                return Err(MutationError::Conflict);
            }
            let base = match (self.dialect, previous) {
                (UpdateDialect::Put, Some(previous)) => previous.clone(),
                _ => table.rows[pos].clone(),
            };
            let record = table.apply(base, patch)?;
            table.rows[pos] = record.clone();
            record
        };
        self.committed::<R>(&FeedEvent::Upserted(record.clone()));
        Ok(record)
    }

    fn delete_now<R: Resource>(
        &self,
        id: &R::Id,
        previous: Option<&R::Record>,
    ) -> Result<(), MutationError<R>> {
        {
            let mut state = self.lock()?;
            state
                .begin::<R>(MockOp::Delete, Some(id))
                .map_err(MockFailure::into_mutation)?;
            let table = state.table::<R>()?;
            let pos = table.position(id).ok_or(DataError::NotFound)?;
            if let Some(previous) = previous
                && self.capabilities.conditional_update
                && !table.same(&table.rows[pos], previous)
            {
                return Err(MutationError::Conflict);
            }
            table.rows.remove(pos);
        }
        self.committed::<R>(&FeedEvent::Deleted(id.clone()));
        Ok(())
    }

    fn begin_bulk<R: Resource>(
        &self,
        op: MockOp,
        needs_precondition: bool,
    ) -> Result<(), MutationError<R>> {
        let mut state = self.lock()?;
        state
            .begin::<R>(op, None)
            .map_err(MockFailure::into_mutation)?;
        state.table::<R>()?;
        if needs_precondition
            && self.bulk_requires_preconditions
            && self.capabilities.conditional_update
        {
            return Err(DataError::unsupported(
                "the backend requires a per-record precondition; bulk forms cannot carry one",
            )
            .into());
        }
        Ok(())
    }
}

impl DriftedRowScript for MockProvider {
    fn script_undecodable_widget_row(
        &self,
        position: usize,
        id: Option<u64>,
        field: Option<WidgetField>,
        message: &str,
    ) {
        self.script_undecodable_row::<Widgets>(position, id, field, message);
    }
}

impl fmt::Debug for MockProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MockProvider")
            .field("capabilities", &self.capabilities)
            .field("dialect", &self.dialect)
            .field(
                "bulk_requires_preconditions",
                &self.bulk_requires_preconditions,
            )
            .field("latency_polls", &self.latency_polls)
            .finish_non_exhaustive()
    }
}

impl DataProvider for MockProvider {
    fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    fn get_list<R: Resource>(
        &self,
        params: GetListParams<R>,
    ) -> impl Future<Output = Result<GetListResult<R>, DataError>> + Send {
        let result = self.list_now(&params);
        let delay = self.delay();
        async move {
            delay.await;
            result
        }
    }

    fn get_one<R: Resource>(
        &self,
        id: R::Id,
    ) -> impl Future<Output = Result<R::Record, DataError>> + Send {
        let result = self.get_one_now::<R>(&id);
        let delay = self.delay();
        async move {
            delay.await;
            result
        }
    }

    fn get_many<R: Resource>(
        &self,
        ids: &[R::Id],
    ) -> impl Future<Output = Result<Vec<R::Record>, DataError>> + Send {
        let result = self.get_many_now::<R>(ids);
        let delay = self.delay();
        async move {
            delay.await;
            result
        }
    }

    fn create<R: Resource>(
        &self,
        payload: &R::CreatePayload,
    ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send {
        let delay = self.delay();
        async move {
            delay.await;
            self.create_now::<R>(payload)
        }
    }

    fn update<R: Resource>(
        &self,
        id: R::Id,
        patch: &UpdatePatch<R>,
        previous: &R::Record,
    ) -> impl Future<Output = Result<R::Record, MutationError<R>>> + Send {
        let delay = self.delay();
        async move {
            delay.await;
            self.update_now(&id, patch, Some(previous))
        }
    }

    fn delete<R: Resource>(
        &self,
        id: R::Id,
        previous: &R::Record,
    ) -> impl Future<Output = Result<(), MutationError<R>>> + Send {
        let delay = self.delay();
        async move {
            delay.await;
            self.delete_now::<R>(&id, Some(previous))
        }
    }

    fn create_many<R: Resource>(
        &self,
        payloads: &[R::CreatePayload],
    ) -> impl Future<Output = Result<BulkResult<R, R::Record>, MutationError<R>>> + Send {
        let delay = self.delay();
        async move {
            delay.await;
            self.begin_bulk::<R>(MockOp::CreateMany, false)?;
            Ok(payloads.iter().map(|p| self.create_now::<R>(p)).collect())
        }
    }

    fn update_many<R: Resource>(
        &self,
        ids: &[R::Id],
        patch: &UpdatePatch<R>,
    ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send {
        let delay = self.delay();
        async move {
            delay.await;
            self.begin_bulk::<R>(MockOp::UpdateMany, true)?;
            Ok(ids
                .iter()
                .map(|id| self.update_now(id, patch, None).map(|_| ()))
                .collect())
        }
    }

    fn delete_many<R: Resource>(
        &self,
        ids: &[R::Id],
    ) -> impl Future<Output = Result<BulkResult<R, ()>, MutationError<R>>> + Send {
        let delay = self.delay();
        async move {
            delay.await;
            self.begin_bulk::<R>(MockOp::DeleteMany, true)?;
            Ok(ids
                .iter()
                .map(|id| self.delete_now::<R>(id, None))
                .collect())
        }
    }
}

impl SyncProvider for MockProvider {
    fn subscribe<R: Resource>(
        &self,
        sink: FeedSink<R>,
    ) -> impl Future<Output = Result<FeedSubscription, DataError>> + Send {
        let result = self.subscribe_now(sink);
        let delay = self.delay();
        async move {
            delay.await;
            result
        }
    }
}

impl MockProvider {
    fn subscribe_now<R: Resource>(&self, sink: FeedSink<R>) -> Result<FeedSubscription, DataError> {
        if !self.capabilities.change_feed {
            return Err(DataError::unsupported("change feed is not declared"));
        }
        let mut state = self.lock()?;
        state
            .begin::<R>(MockOp::Subscribe, None)
            .map_err(MockFailure::into_data)?;
        state.table::<R>()?;
        let token = state.next_token;
        state.next_token += 1;
        state
            .subscribers
            .entry(R::KEY)
            .or_default()
            .push((token, Box::new(sink)));
        let weak: Weak<Mutex<State>> = Arc::downgrade(&self.state);
        Ok(FeedSubscription::new(move || {
            if let Some(state) = weak.upgrade()
                && let Ok(mut state) = state.lock()
                && let Some(subscribers) = state.subscribers.get_mut(R::KEY)
            {
                subscribers.retain(|(t, _)| *t != token);
            }
        }))
    }
}

impl AuthProvider for MockProvider {
    fn check_session(&self) -> impl Future<Output = Result<Identity, DataError>> + Send {
        std::future::ready(Ok(Identity::anonymous()))
    }

    fn login(
        &self,
        _credentials: Credentials,
    ) -> impl Future<Output = Result<Identity, DataError>> + Send {
        std::future::ready(Ok(Identity::anonymous()))
    }

    fn logout(&self) -> impl Future<Output = Result<(), DataError>> + Send {
        std::future::ready(Ok(()))
    }

    fn permission_hints(&self) -> impl Future<Output = Result<PermissionHints, DataError>> + Send {
        std::future::ready(Ok(self.hints.clone()))
    }
}

/// Returns `Pending` (waking itself) a fixed number of times.
struct Latency(u32);

impl Future for Latency {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0 == 0 {
            Poll::Ready(())
        } else {
            self.0 -= 1;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
}

fn encode_cursor(offset: usize) -> OpaqueCursor {
    OpaqueCursor((offset as u64).to_le_bytes().to_vec().into_boxed_slice())
}

fn decode_cursor(cursor: &OpaqueCursor) -> Result<usize, DataError> {
    <[u8; 8]>::try_from(&*cursor.0)
        .ok()
        .and_then(|bytes| usize::try_from(u64::from_le_bytes(bytes)).ok())
        .ok_or_else(|| DataError::unsupported("malformed cursor"))
}

fn matching<R: Resource>(table: &Table<R>, query: &Query<R>) -> Result<Vec<R::Record>, DataError> {
    let get = table.binding.get;
    let needle = query.search.as_ref().map(|s| s.to_lowercase());
    let mut rows = Vec::new();
    for row in &table.rows {
        let mut keep = true;
        for clause in &query.filters {
            keep &= holds(&get(row, clause.field), clause)?;
        }
        if let Some(needle) = &needle {
            keep &= (table.binding.fields)().iter().any(|f| {
                matches!(get(row, *f), FilterValue::Text(text) if text.to_lowercase().contains(needle))
            });
        }
        if keep {
            rows.push(row.clone());
        }
    }
    rows.sort_by(|a, b| {
        query
            .sort
            .iter()
            .map(|(field, dir)| {
                let ord = compare(&get(a, *field), &get(b, *field)).unwrap_or(Ordering::Equal);
                match dir {
                    SortDir::Asc => ord,
                    SortDir::Desc => ord.reverse(),
                }
            })
            .find(|ord| ord.is_ne())
            .unwrap_or(Ordering::Equal)
    });
    Ok(rows)
}

fn holds<R: Resource>(actual: &FilterValue, clause: &FilterClause<R>) -> Result<bool, DataError> {
    let ord = || compare_non_null(actual, &clause.value);
    Ok(match clause.op {
        FilterOp::Eq => ord() == Some(Ordering::Equal),
        FilterOp::Neq => ord().is_some_and(Ordering::is_ne),
        FilterOp::Gt => ord() == Some(Ordering::Greater),
        FilterOp::Gte => matches!(ord(), Some(Ordering::Greater | Ordering::Equal)),
        FilterOp::Lt => ord() == Some(Ordering::Less),
        FilterOp::Lte => matches!(ord(), Some(Ordering::Less | Ordering::Equal)),
        FilterOp::IsNull => *actual == FilterValue::Null,
        FilterOp::IsNotNull => *actual != FilterValue::Null,
        FilterOp::In => match &clause.value {
            FilterValue::List(values) => values
                .iter()
                .any(|v| compare_non_null(actual, v) == Some(Ordering::Equal)),
            other => {
                return Err(DataError::unsupported(format!(
                    "In requires a List, got {other:?}"
                )));
            }
        },
        FilterOp::Contains => match (actual, &clause.value) {
            (FilterValue::Text(text), FilterValue::Text(part)) => text.contains(part.as_str()),
            (FilterValue::Null, FilterValue::Text(_)) => false,
            (_, other) => {
                return Err(DataError::unsupported(format!(
                    "Contains requires Text, got {other:?}"
                )));
            }
        },
    })
}

/// Filter comparison: a null operand matches no comparison (SQL semantics);
/// nullness is tested only by `IsNull` / `IsNotNull`.
fn compare_non_null(a: &FilterValue, b: &FilterValue) -> Option<Ordering> {
    if matches!(a, FilterValue::Null) || matches!(b, FilterValue::Null) {
        None
    } else {
        compare(a, b)
    }
}

/// Sort comparison: nulls order largest, last under Asc and first under Desc.
fn compare(a: &FilterValue, b: &FilterValue) -> Option<Ordering> {
    use FilterValue as V;
    match (a, b) {
        (V::Null, V::Null) => Some(Ordering::Equal),
        (V::Null, _) => Some(Ordering::Greater),
        (_, V::Null) => Some(Ordering::Less),
        (V::Bool(a), V::Bool(b)) => a.partial_cmp(b),
        (V::I32(a), V::I32(b)) => a.partial_cmp(b),
        (V::I64(a), V::I64(b)) => a.partial_cmp(b),
        (V::I32(a), V::I64(b)) => i64::from(*a).partial_cmp(b),
        (V::I64(a), V::I32(b)) => a.partial_cmp(&i64::from(*b)),
        (V::F64(a), V::F64(b)) => a.partial_cmp(b),
        (V::Decimal(a), V::Decimal(b)) => a.partial_cmp(b),
        (V::Text(a), V::Text(b)) => a.partial_cmp(b),
        (V::Date(a), V::Date(b)) => a.partial_cmp(b),
        (V::Time(a), V::Time(b)) => a.partial_cmp(b),
        (V::TimestampNaive(a), V::TimestampNaive(b)) => a.partial_cmp(b),
        (V::TimestampAware(a), V::TimestampAware(b)) => a.partial_cmp(b),
        (V::Uuid(a), V::Uuid(b)) => a.partial_cmp(b),
        _ => None,
    }
}
