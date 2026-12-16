//! Canonical scalar presentation for timestamps, dates, times, and decimals.
//!
//! This module is deliberately headless: it contains no `gpui` imports, emits
//! no focus or input state, and does not read process-global locale or time
//! zone environment per render. [`PresentationContext`](crate::present::PresentationContext)
//! is built at boot and carries the active
//! [`PresentationPolicy`](crate::present::PresentationPolicy) plus machine/named
//! zone resolutions. Rendering is total, while parsing is exact and reports
//! structured [`ParseIssue`](crate::present::ParseIssue) values instead of
//! making hidden DST or decimal
//! choices.
//!
//! Canonical shapes at P0:
//!
//! - aware instants display as `YYYY-MM-DD HH:MM:SS[.fraction] ±HH:MM`, while
//!   their canonical value text uses RFC 9557 shape
//!   `YYYY-MM-DDTHH:MM:SS[.fraction]±HH:MM[Zone/Name]`;
//! - naive timestamps use ISO 8601 `T` in canonical text and the companion
//!   table's space separator in cell text;
//! - dates and times use ISO 8601 components with fractional seconds only when
//!   nonzero;
//! - decimals use exact decimal text with scale preserved.
//!
//! The private zone engine is `jiff` with bundled IANA data as fallback. No
//! `jiff` type appears in this module's public API; public scalar types are
//! `time` types and `rust_decimal::Decimal` only.

mod context;
mod decimal;
mod error;
mod temporal;
mod types;
mod zone;

/// Exact label used when machine-zone resolution is unavailable.
pub const MACHINE_ZONE_UNAVAILABLE_LABEL: &str = "UTC (machine zone unavailable)";

pub use context::{PresentationContext, PresentationPolicy};
pub use decimal::DecimalSpec;
pub use error::{AmbiguousLocalTimeChoice, DecimalParseFailure, ParseIssue};
pub use types::{FormattedValue, PresentationKind, PresentationValue};
pub use zone::{DisplayZone, UnknownDisplayZone, validate_zone};

#[cfg(test)]
mod tests;
