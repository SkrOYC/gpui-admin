//! Typed scalar values, core widget catalog, declarative field rules, and
//! custom widget factory descriptors.

use std::fmt;
use std::marker::PhantomData;

use crate::provider::{FilterValue, Resource};

/// Core widget set (each maps to a verified substrate component).
///
/// [`Widget::FileUpload`] and [`Widget::ImageUpload`] require a configured
/// Object Store; without one they degrade to reference-as-text inputs
/// (CAP-608).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Widget {
    /// Single-line text input.
    Text,
    /// Multi-line text area.
    TextArea,
    /// Integer or floating-point numeric input.
    Number,
    /// Exact decimal numeric input (CAP-312).
    DecimalNumber,
    /// Boolean toggle switch.
    Switch,
    /// Calendar date picker.
    Date,
    /// Date and time picker.
    DateTime,
    /// Wall-clock time picker.
    Time,
    /// Masked password input.
    Password,
    /// Email address input.
    Email,
    /// URL input.
    Url,
    /// Enum option selector.
    EnumSelect,
    /// Related-record selector.
    RelationSelect,
    /// Rich text editor.
    RichText,
    /// Markdown editor.
    Markdown,
    /// Arbitrary binary file upload (requires Object Store).
    FileUpload,
    /// Image upload with preview (requires Object Store).
    ImageUpload,
}

impl Widget {
    /// Returns `true` when this widget is eligible for inline List row
    /// [`FieldBuilder::quick_edit`](super::FieldBuilder::quick_edit) (CAP-310).
    ///
    /// Only the five simple scalar widgets (`Switch`, `EnumSelect`, `Number`,
    /// `DecimalNumber`, `Text`) are permitted.
    #[must_use]
    pub const fn supports_quick_edit(self) -> bool {
        matches!(
            self,
            Self::Switch | Self::EnumSelect | Self::Number | Self::DecimalNumber | Self::Text
        )
    }
}

impl fmt::Display for Widget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// Typed scalar mirror of [`FilterValue`], used by declarative [`FieldRule`]s
/// and layer-2 domain validators.
///
/// Exact decimals stay in [`rust_decimal::Decimal`] (never routed through
/// `F64`, CAP-312), and temporal kinds remain distinct so rendering never
/// fabricates zone conversions (CAP-211).
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    /// SQL-style null.
    Null,
    /// Boolean.
    Bool(bool),
    /// 32-bit signed integer.
    I32(i32),
    /// 64-bit signed integer.
    I64(i64),
    /// Binary floating-point number (never used for exact decimals).
    F64(f64),
    /// Exact decimal value.
    Decimal(rust_decimal::Decimal),
    /// UTF-8 text.
    Text(String),
    /// Calendar date.
    Date(time::Date),
    /// Wall-clock time of day.
    Time(time::Time),
    /// Timestamp without a time zone, rendered verbatim.
    TimestampNaive(time::PrimitiveDateTime),
    /// Timestamp with an offset, converted only at display.
    TimestampAware(time::OffsetDateTime),
    /// Universally unique identifier.
    Uuid(uuid::Uuid),
}

impl From<FieldValue> for FilterValue {
    fn from(value: FieldValue) -> Self {
        match value {
            FieldValue::Null => Self::Null,
            FieldValue::Bool(v) => Self::Bool(v),
            FieldValue::I32(v) => Self::I32(v),
            FieldValue::I64(v) => Self::I64(v),
            FieldValue::F64(v) => Self::F64(v),
            FieldValue::Decimal(v) => Self::Decimal(v),
            FieldValue::Text(v) => Self::Text(v),
            FieldValue::Date(v) => Self::Date(v),
            FieldValue::Time(v) => Self::Time(v),
            FieldValue::TimestampNaive(v) => Self::TimestampNaive(v),
            FieldValue::TimestampAware(v) => Self::TimestampAware(v),
            FieldValue::Uuid(v) => Self::Uuid(v),
        }
    }
}

/// Error returned when converting a non-scalar [`FilterValue::List`] into a
/// scalar [`FieldValue`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("FilterValue::List is not a scalar FieldValue")]
pub struct NonScalarFilterValue;

impl TryFrom<FilterValue> for FieldValue {
    type Error = NonScalarFilterValue;

    fn try_from(value: FilterValue) -> Result<Self, Self::Error> {
        match value {
            FilterValue::Null => Ok(Self::Null),
            FilterValue::Bool(v) => Ok(Self::Bool(v)),
            FilterValue::I32(v) => Ok(Self::I32(v)),
            FilterValue::I64(v) => Ok(Self::I64(v)),
            FilterValue::F64(v) => Ok(Self::F64(v)),
            FilterValue::Decimal(v) => Ok(Self::Decimal(v)),
            FilterValue::Text(v) => Ok(Self::Text(v)),
            FilterValue::Date(v) => Ok(Self::Date(v)),
            FilterValue::Time(v) => Ok(Self::Time(v)),
            FilterValue::TimestampNaive(v) => Ok(Self::TimestampNaive(v)),
            FilterValue::TimestampAware(v) => Ok(Self::TimestampAware(v)),
            FilterValue::Uuid(v) => Ok(Self::Uuid(v)),
            FilterValue::List(_) => Err(NonScalarFilterValue),
        }
    }
}

impl From<bool> for FieldValue {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<i32> for FieldValue {
    fn from(v: i32) -> Self {
        Self::I32(v)
    }
}

impl From<i64> for FieldValue {
    fn from(v: i64) -> Self {
        Self::I64(v)
    }
}

impl From<f64> for FieldValue {
    fn from(v: f64) -> Self {
        Self::F64(v)
    }
}

impl From<rust_decimal::Decimal> for FieldValue {
    fn from(v: rust_decimal::Decimal) -> Self {
        Self::Decimal(v)
    }
}

impl From<String> for FieldValue {
    fn from(v: String) -> Self {
        Self::Text(v)
    }
}

impl From<&str> for FieldValue {
    fn from(v: &str) -> Self {
        Self::Text(v.to_owned())
    }
}

impl From<time::Date> for FieldValue {
    fn from(v: time::Date) -> Self {
        Self::Date(v)
    }
}

impl From<time::Time> for FieldValue {
    fn from(v: time::Time) -> Self {
        Self::Time(v)
    }
}

impl From<time::PrimitiveDateTime> for FieldValue {
    fn from(v: time::PrimitiveDateTime) -> Self {
        Self::TimestampNaive(v)
    }
}

impl From<time::OffsetDateTime> for FieldValue {
    fn from(v: time::OffsetDateTime) -> Self {
        Self::TimestampAware(v)
    }
}

impl From<uuid::Uuid> for FieldValue {
    fn from(v: uuid::Uuid) -> Self {
        Self::Uuid(v)
    }
}

/// Closed declarative validation rule set (Q12 ruling).
///
/// Requiredness is NOT a `FieldRule` — it is carried by
/// [`FieldBuilder::required`](super::FieldBuilder::required) and payload shape.
/// Enum membership is also excluded because enum types carry it structurally.
/// Backend validation always overrides any client verdict (CAP-305).
#[derive(Clone, Debug, PartialEq)]
pub enum FieldRule {
    /// Inclusive lower bound over a typed scalar value.
    Min(FieldValue),
    /// Inclusive upper bound over a typed scalar value.
    Max(FieldValue),
    /// Maximum text length in Unicode scalar values.
    MaxLength(usize),
    /// Regular expression pattern the text value must match.
    Pattern(&'static str),
}

/// Escape hatch for a custom input widget (CAP-903, P1 — signature reserved at
/// v0.1).
pub struct CustomWidgetFactory<R: Resource> {
    id: &'static str,
    _marker: PhantomData<fn() -> R>,
}

impl<R: Resource> CustomWidgetFactory<R> {
    /// Creates a descriptor for a custom widget factory identified by `id`.
    #[must_use]
    pub const fn new(id: &'static str) -> Self {
        Self {
            id,
            _marker: PhantomData,
        }
    }

    /// The stable identifier of this custom widget factory.
    #[must_use]
    pub const fn id(&self) -> &'static str {
        self.id
    }
}

impl<R: Resource> Clone for CustomWidgetFactory<R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R: Resource> Copy for CustomWidgetFactory<R> {}

impl<R: Resource> PartialEq for CustomWidgetFactory<R> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<R: Resource> Eq for CustomWidgetFactory<R> {}

impl<R: Resource> fmt::Debug for CustomWidgetFactory<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CustomWidgetFactory")
            .field("resource", &R::KEY)
            .field("id", &self.id)
            .finish()
    }
}
