//! Scalar presentation vocabulary shared by formatting and parsing.

use std::fmt;

/// A scalar kind whose presentation is governed by the canonical presentation
/// contract.
///
/// Text, booleans, UUIDs, and nulls are outside the pinned P0
/// temporal-and-number table in ADR-013; this enum intentionally covers only
/// the scalar kinds whose canonical presentation that decision governs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PresentationKind {
    /// An instant with an explicit UTC offset (`time::OffsetDateTime`).
    TimestampAware,
    /// A date-time without zone information (`time::PrimitiveDateTime`).
    TimestampNaive,
    /// A calendar date (`time::Date`).
    Date,
    /// A wall-clock time of day (`time::Time`).
    Time,
    /// An exact decimal (`rust_decimal::Decimal`).
    Decimal,
    /// A 32-bit signed integer.
    I32,
    /// A 64-bit signed integer.
    I64,
    /// A binary floating-point number. Exact decimals never use this kind.
    F64,
}

impl PresentationKind {
    /// Stable lowercase name used in diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TimestampAware => "aware timestamp",
            Self::TimestampNaive => "naive timestamp",
            Self::Date => "date",
            Self::Time => "time",
            Self::Decimal => "decimal",
            Self::I32 => "32-bit integer",
            Self::I64 => "64-bit integer",
            Self::F64 => "64-bit float",
        }
    }
}

impl fmt::Display for PresentationKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A typed scalar value accepted by [`PresentationContext::format`](super::PresentationContext::format).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum PresentationValue {
    /// An instant with an explicit UTC offset.
    TimestampAware(time::OffsetDateTime),
    /// A date-time without zone information.
    TimestampNaive(time::PrimitiveDateTime),
    /// A calendar date.
    Date(time::Date),
    /// A wall-clock time of day.
    Time(time::Time),
    /// An exact decimal.
    Decimal(rust_decimal::Decimal),
    /// A 32-bit signed integer.
    I32(i32),
    /// A 64-bit signed integer.
    I64(i64),
    /// A binary floating-point number.
    F64(f64),
}

impl PresentationValue {
    /// The kind of this value.
    #[must_use]
    pub const fn kind(self) -> PresentationKind {
        match self {
            Self::TimestampAware(_) => PresentationKind::TimestampAware,
            Self::TimestampNaive(_) => PresentationKind::TimestampNaive,
            Self::Date(_) => PresentationKind::Date,
            Self::Time(_) => PresentationKind::Time,
            Self::Decimal(_) => PresentationKind::Decimal,
            Self::I32(_) => PresentationKind::I32,
            Self::I64(_) => PresentationKind::I64,
            Self::F64(_) => PresentationKind::F64,
        }
    }
}

impl From<time::OffsetDateTime> for PresentationValue {
    fn from(value: time::OffsetDateTime) -> Self {
        Self::TimestampAware(value)
    }
}

impl From<time::PrimitiveDateTime> for PresentationValue {
    fn from(value: time::PrimitiveDateTime) -> Self {
        Self::TimestampNaive(value)
    }
}

impl From<time::Date> for PresentationValue {
    fn from(value: time::Date) -> Self {
        Self::Date(value)
    }
}

impl From<time::Time> for PresentationValue {
    fn from(value: time::Time) -> Self {
        Self::Time(value)
    }
}

impl From<rust_decimal::Decimal> for PresentationValue {
    fn from(value: rust_decimal::Decimal) -> Self {
        Self::Decimal(value)
    }
}

impl From<i32> for PresentationValue {
    fn from(value: i32) -> Self {
        Self::I32(value)
    }
}

impl From<i64> for PresentationValue {
    fn from(value: i64) -> Self {
        Self::I64(value)
    }
}

impl From<f64> for PresentationValue {
    fn from(value: f64) -> Self {
        Self::F64(value)
    }
}

/// The result of formatting one scalar under the canonical policy.
///
/// `text` is the Operator-visible cell text. `canonical` is the
/// policy-independent value text that Drafts and Deep Links store. They differ
/// for timestamps: cell text follows the companion table's space separator,
/// while canonical timestamp text uses the ISO/RFC `T` separator. Aware
/// canonical text is RFC 9557-shaped and includes the bracketed zone name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormattedValue {
    text: String,
    canonical: String,
    zone_label: Option<String>,
    machine_zone_unavailable: bool,
}

impl FormattedValue {
    pub(crate) fn new(
        text: String,
        canonical: String,
        zone_label: Option<String>,
        machine_zone_unavailable: bool,
    ) -> Self {
        Self {
            text,
            canonical,
            zone_label,
            machine_zone_unavailable,
        }
    }

    pub(crate) fn unzoned(text: String, canonical: String) -> Self {
        Self::new(text, canonical, None, false)
    }

    /// Operator-visible cell text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Policy-independent canonical value text.
    #[must_use]
    pub fn canonical(&self) -> &str {
        &self.canonical
    }

    /// Zone label belonging to an aware timestamp, when applicable.
    ///
    /// The label is deliberately outside [`Self::text`] so a List header or
    /// Field label can carry it once rather than repeating it in every cell.
    #[must_use]
    pub fn zone_label(&self) -> Option<&str> {
        self.zone_label.as_deref()
    }

    /// Whether this value was rendered through the UTC fallback because the
    /// machine zone was unavailable.
    #[must_use]
    pub const fn is_machine_zone_unavailable(&self) -> bool {
        self.machine_zone_unavailable
    }

    /// Consumes the value and returns its Operator-visible text.
    #[must_use]
    pub fn into_text(self) -> String {
        self.text
    }

    /// Consumes the value and returns its canonical text.
    #[must_use]
    pub fn into_canonical(self) -> String {
        self.canonical
    }
}

impl fmt::Display for FormattedValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}
