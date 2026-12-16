//! Exact decimal formatting and parsing.

use rust_decimal::Decimal;

use super::error::{DecimalParseFailure, ParseIssue};
use super::types::PresentationKind;

/// Captured decimal column metadata applied to input parsing.
///
/// Snapshot format 3 will be able to carry SQL-style precision and scale. The
/// presentation parser accepts that metadata now without requiring every call
/// site to have it: both constraints are optional, and
/// [`DecimalSpec::UNCONSTRAINED`] applies neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DecimalSpec {
    precision: Option<u32>,
    scale: Option<u32>,
}

impl DecimalSpec {
    /// No precision or scale constraint.
    pub const UNCONSTRAINED: Self = Self {
        precision: None,
        scale: None,
    };

    /// Creates a constraint pair from optional precision and scale metadata.
    #[must_use]
    pub const fn new(precision: Option<u32>, scale: Option<u32>) -> Self {
        Self { precision, scale }
    }

    /// Creates a scale-only constraint.
    #[must_use]
    pub const fn scale_only(scale: u32) -> Self {
        Self::new(None, Some(scale))
    }

    /// Maximum total significant digits, when captured.
    #[must_use]
    pub const fn precision(self) -> Option<u32> {
        self.precision
    }

    /// Maximum fractional digits, when captured.
    #[must_use]
    pub const fn scale(self) -> Option<u32> {
        self.scale
    }
}

#[derive(Clone, Copy, Debug)]
struct DecimalGrammar {
    precision: u32,
    scale: u32,
    integer_digits: u32,
}

fn ascii_digit(byte: u8) -> bool {
    byte.is_ascii_digit()
}

fn bounded_u32(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

/// Scans the exact pinned grammar `-?\d+(\.\d+)?` and computes input scale and
/// significant precision. This deliberately runs before `Decimal` parsing so
/// the more permissive `rust_decimal` lexer can never admit exponents,
/// grouping separators, leading plus signs, bare decimal points, or whitespace.
fn scan_decimal_grammar(raw: &str) -> Option<DecimalGrammar> {
    let bytes = raw.as_bytes();
    let mut pos = usize::from(bytes.first() == Some(&b'-'));

    let integer_start = pos;
    while bytes.get(pos).copied().is_some_and(ascii_digit) {
        pos += 1;
    }
    let integer_end = pos;
    if integer_end == integer_start {
        return None;
    }

    let mut fractional_start = pos;
    let mut fractional_end = pos;
    if bytes.get(pos) == Some(&b'.') {
        pos += 1;
        fractional_start = pos;
        while bytes.get(pos).copied().is_some_and(ascii_digit) {
            pos += 1;
        }
        fractional_end = pos;
        if fractional_end == fractional_start {
            return None;
        }
    }

    if pos != bytes.len() {
        return None;
    }

    let integer_digit_slice = &bytes[integer_start..integer_end];
    let fractional_digits = &bytes[fractional_start..fractional_end];
    let digit_count = integer_digit_slice.len() + fractional_digits.len();
    let first_significant = integer_digit_slice
        .iter()
        .chain(fractional_digits)
        .position(|digit| *digit != b'0');
    let precision = first_significant.map_or(1, |first| bounded_u32(digit_count - first));
    let integer_digits = bounded_u32(
        integer_digit_slice
            .iter()
            .skip_while(|digit| **digit == b'0')
            .count(),
    );

    Some(DecimalGrammar {
        precision,
        scale: bounded_u32(fractional_digits.len()),
        integer_digits,
    })
}

fn syntax(input: &str) -> ParseIssue {
    ParseIssue::Syntax {
        kind: PresentationKind::Decimal,
        input: input.to_owned(),
        detail: "expected -?digits with an optional .digits fraction",
    }
}

fn inexact(input: &str, failure: DecimalParseFailure) -> ParseIssue {
    ParseIssue::InexactDecimal {
        input: input.to_owned(),
        failure,
    }
}

fn decimal_failure(error: &rust_decimal::Error) -> DecimalParseFailure {
    match error {
        rust_decimal::Error::Underflow | rust_decimal::Error::ScaleExceedsMaximumPrecision(_) => {
            DecimalParseFailure::Underflow
        }
        // Grammar validation rules out lexical `ErrorString` inputs before
        // conversion. Any remaining representation failure is a finite-range
        // overflow rather than a reason to round or fall back to floats.
        rust_decimal::Error::ExceedsMaximumPossibleValue
        | rust_decimal::Error::LessThanMinimumPossibleValue
        | rust_decimal::Error::ConversionTo(_)
        | rust_decimal::Error::ErrorString(_) => DecimalParseFailure::Overflow,
    }
}

/// Parses exact decimal text under the pinned grammar and metadata constraints.
///
/// This always uses [`Decimal::from_str_exact`]; there is no floating-point
/// path anywhere in decimal presentation.
pub(crate) fn parse_decimal_value(raw: &str, spec: DecimalSpec) -> Result<Decimal, ParseIssue> {
    let Some(grammar) = scan_decimal_grammar(raw) else {
        return Err(syntax(raw));
    };

    if let Some(maximum) = spec.scale()
        && grammar.scale > maximum
    {
        return Err(inexact(
            raw,
            DecimalParseFailure::ExcessScale {
                found: grammar.scale,
                maximum,
            },
        ));
    }

    if let Some(maximum) = spec.precision() {
        // SQL NUMERIC(p, s) reserves `s` digits of the total precision for the
        // fractional part, leaving at most `p - s` significant integer digits.
        // Because the column stores values at scale `s`, an integer-part
        // overflow requires `integer_digits + s` total digits even when the
        // input omits some or all fractional digits. `saturating_sub` keeps
        // inconsistent metadata with `s > p` total instead of underflowing.
        if let Some(maximum_scale) = spec.scale()
            && grammar.integer_digits > maximum.saturating_sub(maximum_scale)
        {
            return Err(inexact(
                raw,
                DecimalParseFailure::ExcessPrecision {
                    found: grammar.integer_digits.saturating_add(maximum_scale),
                    maximum,
                },
            ));
        }

        if grammar.precision > maximum {
            return Err(inexact(
                raw,
                DecimalParseFailure::ExcessPrecision {
                    found: grammar.precision,
                    maximum,
                },
            ));
        }
    }

    Decimal::from_str_exact(raw).map_err(|error| inexact(raw, decimal_failure(&error)))
}

/// Formats a decimal with its scale preserved exactly as `rust_decimal` stores it.
pub(crate) fn format_decimal_value(value: Decimal) -> String {
    value.to_string()
}
