//! Presentation parse errors.

use super::types::PresentationKind;

/// One explicit resolution of a local time inside a DST fold.
///
/// `offset` is the offset the Operator must choose explicitly. `instant` is
/// the exact aware instant produced by that choice; its offset is the same as
/// `offset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbiguousLocalTimeChoice {
    /// Candidate UTC offset.
    pub offset: time::UtcOffset,
    /// Exact instant represented by the local time at [`Self::offset`].
    pub instant: time::OffsetDateTime,
}

/// Why exact decimal input was rejected after passing the decimal grammar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DecimalParseFailure {
    /// The value is outside `rust_decimal::Decimal`'s finite range.
    #[error("decimal overflow")]
    Overflow,
    /// The value has nonzero significance below the representable scale.
    #[error("decimal underflow")]
    Underflow,
    /// The input carries more fractional digits than the captured column scale.
    #[error("decimal scale {found} exceeds captured column scale {maximum}")]
    ExcessScale {
        /// Fractional digits present in the input.
        found: u32,
        /// Maximum fractional digits permitted by the column metadata.
        maximum: u32,
    },
    /// The input carries more significant digits than the captured column precision.
    #[error("decimal precision {found} exceeds captured column precision {maximum}")]
    ExcessPrecision {
        /// Significant digits present in the input.
        found: u32,
        /// Maximum significant digits permitted by the column metadata.
        maximum: u32,
    },
}

/// A parse failure for canonical or Operator-entered presentation text.
///
/// Gap and fold variants deliberately carry structured data rather than only
/// prose. In particular, a fold carries both explicit offset choices; the
/// parser never silently applies a zone database's compatibility rule.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ParseIssue {
    /// The input does not satisfy the scalar's canonical grammar.
    #[error("invalid {kind} syntax in `{input}`: {detail}")]
    Syntax {
        /// Scalar kind being parsed.
        kind: PresentationKind,
        /// Rejected input.
        input: String,
        /// Stable explanation of the grammar violation.
        detail: &'static str,
    },

    /// A local aware-timestamp input falls inside a DST gap and therefore does
    /// not exist in the selected zone.
    #[error(
        "local time {input} does not exist in zone `{zone}` (DST gap between offsets {before} and {after})"
    )]
    NonexistentLocalTime {
        /// Naive local date-time that was rejected.
        input: time::PrimitiveDateTime,
        /// Zone in which the local time does not exist.
        zone: String,
        /// Offset immediately before the gap.
        before: time::UtcOffset,
        /// Offset immediately after the gap.
        after: time::UtcOffset,
    },

    /// A local aware-timestamp input falls inside a DST fold and therefore has
    /// two exact interpretations.
    #[error(
        "local time {input} is ambiguous in zone `{zone}`; choose offset {} or {}",
        first.offset, second.offset
    )]
    AmbiguousLocalTime {
        /// Naive local date-time that was rejected.
        input: time::PrimitiveDateTime,
        /// Zone in which the local time is ambiguous.
        zone: String,
        /// Earlier instant in the fold (the offset before the transition).
        first: AmbiguousLocalTimeChoice,
        /// Later instant in the fold (the offset after the transition).
        second: AmbiguousLocalTimeChoice,
    },

    /// Zone/offset text was attached to a naive scalar that must never touch a
    /// zone.
    #[error("{kind} input `{input}` must not carry an offset or zone")]
    OffsetOnNaive {
        /// Naive scalar kind being parsed.
        kind: PresentationKind,
        /// Rejected input.
        input: String,
    },

    /// Decimal input passed the `-?\d+(\.\d+)?` grammar but cannot be
    /// represented exactly under the applicable constraints.
    #[error("inexact decimal `{input}`: {failure}")]
    InexactDecimal {
        /// Rejected input.
        input: String,
        /// Exactness failure.
        failure: DecimalParseFailure,
    },

    /// A bracketed zone annotation or effective parse zone could not be
    /// resolved. Declared zones should normally be rejected earlier at boot.
    #[error("unknown time zone `{zone}`")]
    UnknownZone {
        /// Unresolved zone name.
        zone: String,
    },

    /// The scalar is syntactically valid but outside the range representable
    /// by the public `time` scalar or the private zone engine.
    #[error("{kind} input `{input}` is outside the representable range")]
    OutOfRange {
        /// Scalar kind being parsed.
        kind: PresentationKind,
        /// Rejected input.
        input: String,
    },
}
