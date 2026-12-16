//! Tests for canonical presentation semantics.

use std::fmt;
use std::sync::{Arc, Mutex};

use rust_decimal::Decimal;
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};
use tracing::field::{Field, Visit};
use tracing::{Event, Metadata, Subscriber, span};

use super::*;
use crate::registry::assert::{
    BootAssertionError, RegistrationSet as BootRegistrationSet, check_boot_registrations,
};

fn date(year: i32, month: u8, day: u8) -> Date {
    Date::from_calendar_date(year, Month::try_from(month).expect("valid month"), day)
        .expect("valid date")
}

fn clock(hour: u8, minute: u8, second: u8, nanosecond: u32) -> Time {
    Time::from_hms_nano(hour, minute, second, nanosecond).expect("valid time")
}

fn naive(
    year: i32,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    nanosecond: u32,
) -> PrimitiveDateTime {
    PrimitiveDateTime::new(
        date(year, month, day),
        clock(hour, minute, second, nanosecond),
    )
}

fn offset(hour: i8, minute: i8) -> UtcOffset {
    UtcOffset::from_hms(hour, minute, 0).expect("valid test offset")
}

fn utc_datetime(
    year: i32,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    nanosecond: u32,
) -> OffsetDateTime {
    naive(year, month, day, hour, minute, second, nanosecond).assume_offset(UtcOffset::UTC)
}

fn assert_roundtrip(context: &PresentationContext, value: PresentationValue, zone: DisplayZone) {
    let formatted = context.format(value, zone);
    for raw in [
        formatted.text().to_owned(),
        formatted.canonical().to_owned(),
    ] {
        let parsed = context
            .parse(value.kind(), &raw, zone)
            .unwrap_or_else(|error| panic!("failed to parse `{raw}`: {error}"));
        assert_eq!(parsed, value, "round-trip through `{raw}` in {zone}");
    }
}

#[test]
fn aware_instant_formats_exact_companion_example_in_berlin() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let instant = utc_datetime(2026, 11, 30, 0, 53, 20, 123_456_000);
    let zone = DisplayZone::Named("Europe/Berlin");

    let formatted = context.format(instant, zone);
    assert_eq!(formatted.text(), "2026-11-30 01:53:20.123456 +01:00");
    assert_eq!(
        formatted.canonical(),
        "2026-11-30T01:53:20.123456+01:00[Europe/Berlin]"
    );
    assert_eq!(formatted.zone_label(), Some("Europe/Berlin"));
    assert!(!formatted.is_machine_zone_unavailable());

    assert_eq!(
        context
            .parse(
                PresentationKind::TimestampAware,
                formatted.canonical(),
                zone
            )
            .expect("canonical aware text parses"),
        PresentationValue::TimestampAware(instant)
    );
}

#[test]
fn scalar_round_trips_hold_in_required_injected_zones() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let zones = [
        DisplayZone::Named("UTC"),
        DisplayZone::Named("Europe/Berlin"),
        DisplayZone::Named("America/New_York"),
        DisplayZone::Named("Pacific/Chatham"),
    ];
    let values = [
        PresentationValue::TimestampAware(utc_datetime(2024, 1, 15, 12, 34, 56, 123_456_789)),
        PresentationValue::TimestampNaive(naive(2024, 2, 29, 23, 59, 58, 120_000_000)),
        PresentationValue::Date(date(2024, 2, 29)),
        PresentationValue::Time(clock(1, 53, 20, 123_456_789)),
        PresentationValue::Decimal(Decimal::new(1050, 2)),
        PresentationValue::I32(-2_147_483_648),
        PresentationValue::I64(9_223_372_036_854_775_807),
        PresentationValue::F64(6.25),
    ];

    for zone in zones {
        for value in values {
            assert_roundtrip(&context, value, zone);
        }
    }
}

#[test]
fn temporal_fraction_is_trimmed_but_exact() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let value = naive(2024, 2, 29, 1, 2, 3, 120_000_000);
    let formatted = context.format(value, DisplayZone::Machine);

    assert_eq!(formatted.text(), "2024-02-29 01:02:03.12");
    assert_eq!(formatted.canonical(), "2024-02-29T01:02:03.12");
    assert_eq!(
        context
            .parse(
                PresentationKind::TimestampNaive,
                formatted.canonical(),
                DisplayZone::Machine,
            )
            .expect("fraction round-trip"),
        PresentationValue::TimestampNaive(value)
    );

    let whole = context.format(naive(2024, 2, 29, 1, 2, 3, 0), DisplayZone::Machine);
    assert_eq!(whole.text(), "2024-02-29 01:02:03");
}

#[test]
fn leap_dates_and_midnight_times_round_trip() {
    let context = PresentationContext::with_machine_zone(Some("America/New_York"));
    assert_roundtrip(
        &context,
        PresentationValue::Date(date(2024, 2, 29)),
        DisplayZone::Machine,
    );
    assert_roundtrip(
        &context,
        PresentationValue::Time(clock(0, 0, 0, 1)),
        DisplayZone::Machine,
    );
    assert_eq!(
        context
            .parse(PresentationKind::Date, "2023-02-29", DisplayZone::Machine)
            .expect_err("non-leap date"),
        ParseIssue::Syntax {
            kind: PresentationKind::Date,
            input: "2023-02-29".to_owned(),
            detail: "expected YYYY-MM-DD",
        }
    );
}

#[test]
fn machine_zone_injection_controls_aware_rendering() {
    let context = PresentationContext::with_machine_zone(Some("America/New_York"));
    let instant = utc_datetime(2024, 7, 1, 12, 0, 0, 0);

    let formatted = context.format(instant, DisplayZone::Machine);
    assert_eq!(formatted.text(), "2024-07-01 08:00:00 -04:00");
    assert_eq!(
        formatted.canonical(),
        "2024-07-01T08:00:00-04:00[America/New_York]"
    );
    assert_eq!(formatted.zone_label(), Some("America/New_York"));
    assert_eq!(context.machine_zone_label(), "America/New_York");
}

#[test]
fn chatham_zone_uses_real_iana_rules() {
    let context = PresentationContext::with_machine_zone(Some("Pacific/Chatham"));
    assert!(validate_zone(DisplayZone::Named("Pacific/Chatham")).is_ok());

    let formatted = context.format(utc_datetime(2024, 1, 15, 0, 0, 0, 0), DisplayZone::Machine);
    assert_eq!(formatted.text(), "2024-01-15 13:45:00 +13:45");
    assert_eq!(formatted.zone_label(), Some("Pacific/Chatham"));
}

#[test]
fn naive_values_are_identical_under_every_machine_zone() {
    let berlin = PresentationContext::with_machine_zone(Some("Europe/Berlin"));
    let chatham = PresentationContext::with_machine_zone(Some("Pacific/Chatham"));
    let unavailable = PresentationContext::with_machine_zone(None);
    let values = [
        PresentationValue::TimestampNaive(naive(2024, 2, 29, 12, 34, 56, 123)),
        PresentationValue::Date(date(2024, 2, 29)),
        PresentationValue::Time(clock(12, 34, 56, 123)),
    ];

    for value in values {
        let expected = berlin.format(value, DisplayZone::Machine);
        assert_eq!(chatham.format(value, DisplayZone::Machine), expected);
        assert_eq!(unavailable.format(value, DisplayZone::Machine), expected);
        assert_eq!(expected.zone_label(), None);
    }
}

#[test]
fn naive_kinds_reject_offsets_z_and_zone_annotations() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let cases = [
        (PresentationKind::TimestampNaive, "2024-01-01T00:00:00Z"),
        (
            PresentationKind::TimestampNaive,
            "2024-01-01T00:00:00+01:00",
        ),
        (PresentationKind::TimestampNaive, "2024-01-01T00:00:00[UTC]"),
        (PresentationKind::Date, "2024-01-01Z"),
        (PresentationKind::Date, "2024-01-01+01:00"),
        (PresentationKind::Date, "2024-01-01[UTC]"),
        (PresentationKind::Time, "00:00:00Z"),
        (PresentationKind::Time, "00:00:00+01:00"),
        (PresentationKind::Time, "00:00:00[UTC]"),
    ];

    for (kind, raw) in cases {
        assert!(
            matches!(
                context.parse(kind, raw, DisplayZone::Machine),
                Err(ParseIssue::OffsetOnNaive { .. })
            ),
            "{kind} input `{raw}` must reject zone data"
        );
    }
}

#[test]
fn naive_kinds_classify_aware_display_and_rfc9557_text_as_offset_input() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let cases = [
        (
            PresentationKind::TimestampNaive,
            "2026-11-30 01:53:20 +01:00",
        ),
        (
            PresentationKind::TimestampNaive,
            "2026-11-30T01:53:20+01:00[Europe/Berlin]",
        ),
        (
            PresentationKind::TimestampNaive,
            "2026-11-30T01:53:20-03:30:15[America/St_Johns]",
        ),
        (PresentationKind::Date, "2026-11-30 +01:00"),
        (PresentationKind::Date, "2026-11-30+01:00[UTC]"),
        (PresentationKind::Date, "2026-11-30Z[UTC]"),
        (PresentationKind::Time, "01:53:20 +01:00"),
        (PresentationKind::Time, "01:53:20+01:00[Europe/Berlin]"),
        (PresentationKind::Time, "01:53:20Z[UTC]"),
    ];

    for (kind, raw) in cases {
        assert!(
            matches!(
                context.parse(kind, raw, DisplayZone::Machine),
                Err(ParseIssue::OffsetOnNaive {
                    kind: found_kind,
                    ref input,
                }) if found_kind == kind && input == raw
            ),
            "{kind} aware input `{raw}` must be classified as OffsetOnNaive"
        );
    }
}

#[test]
fn naive_kinds_keep_malformed_aware_text_as_syntax_errors() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let cases = [
        (PresentationKind::Date, "not-a-date[UTC]"),
        (PresentationKind::Date, "2026-13-99+01:00"),
        (
            PresentationKind::TimestampNaive,
            "2026-11-30T01:53:20 garbage",
        ),
        (
            PresentationKind::TimestampNaive,
            "2026-11-30T01:53:20  +01:00",
        ),
        (PresentationKind::Time, "01:53:20 garbage[UTC]"),
    ];

    for (kind, raw) in cases {
        assert!(
            matches!(
                context.parse(kind, raw, DisplayZone::Machine),
                Err(ParseIssue::Syntax {
                    kind: found_kind,
                    ..
                }) if found_kind == kind
            ),
            "{kind} malformed input `{raw}` must remain a syntax error"
        );
    }
}

#[test]
fn dst_gap_is_rejected_with_both_transition_offsets() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let zone = DisplayZone::Named("America/New_York");
    let error = context
        .parse(
            PresentationKind::TimestampAware,
            "2025-03-09T02:30:00",
            zone,
        )
        .expect_err("the New York spring-forward gap must not resolve");

    match error {
        ParseIssue::NonexistentLocalTime {
            input,
            zone: zone_name,
            before,
            after,
        } => {
            assert_eq!(input, naive(2025, 3, 9, 2, 30, 0, 0));
            assert_eq!(zone_name, "America/New_York");
            assert_eq!(before, offset(-5, 0));
            assert_eq!(after, offset(-4, 0));
        }
        other => panic!("expected a DST gap error, got {other:?}"),
    }
}

#[test]
fn dst_fold_reports_both_offsets_and_requires_explicit_choice() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let zone = DisplayZone::Named("America/New_York");
    let error = context
        .parse(
            PresentationKind::TimestampAware,
            "2025-11-02T01:30:00",
            zone,
        )
        .expect_err("the New York fall-back fold must be ambiguous");

    let (first, second) = match error {
        ParseIssue::AmbiguousLocalTime {
            input,
            zone: zone_name,
            first,
            second,
        } => {
            assert_eq!(input, naive(2025, 11, 2, 1, 30, 0, 0));
            assert_eq!(zone_name, "America/New_York");
            (first, second)
        }
        other => panic!("expected a DST fold error, got {other:?}"),
    };

    assert_eq!(first.offset, offset(-4, 0));
    assert_eq!(second.offset, offset(-5, 0));
    assert!(first.instant < second.instant);

    for (raw, expected) in [
        ("2025-11-02T01:30:00-04:00", first),
        ("2025-11-02T01:30:00-05:00", second),
        ("2025-11-02T01:30:00-04:00[America/New_York]", first),
        ("2025-11-02T01:30:00-05:00[America/New_York]", second),
    ] {
        assert_eq!(
            context
                .parse(PresentationKind::TimestampAware, raw, zone)
                .expect("explicit offset chooses one fold side"),
            PresentationValue::TimestampAware(expected.instant)
        );
    }
}

#[test]
fn berlin_and_chatham_transition_corpus_covers_named_zone_dst_rules() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));

    for (zone_name, raw, before, after) in [
        (
            "Europe/Berlin",
            "2025-03-30T02:30:00",
            offset(1, 0),
            offset(2, 0),
        ),
        (
            "Pacific/Chatham",
            "2025-09-28T03:00:00",
            offset(12, 45),
            offset(13, 45),
        ),
    ] {
        let error = context
            .parse(
                PresentationKind::TimestampAware,
                raw,
                DisplayZone::Named(zone_name),
            )
            .expect_err("gap corpus input must not resolve");
        match error {
            ParseIssue::NonexistentLocalTime {
                zone,
                before: found_before,
                after: found_after,
                ..
            } => {
                assert_eq!(zone, zone_name);
                assert_eq!(found_before, before);
                assert_eq!(found_after, after);
            }
            other => panic!("expected a DST gap error for {zone_name}, got {other:?}"),
        }
    }

    for (zone_name, raw, first_offset, second_offset) in [
        (
            "Europe/Berlin",
            "2025-10-26T02:30:00",
            offset(2, 0),
            offset(1, 0),
        ),
        (
            "Pacific/Chatham",
            "2025-04-06T03:00:00",
            offset(13, 45),
            offset(12, 45),
        ),
    ] {
        let error = context
            .parse(
                PresentationKind::TimestampAware,
                raw,
                DisplayZone::Named(zone_name),
            )
            .expect_err("fold corpus input must be ambiguous");
        match error {
            ParseIssue::AmbiguousLocalTime {
                zone,
                first,
                second,
                ..
            } => {
                assert_eq!(zone, zone_name);
                assert_eq!(first.offset, first_offset);
                assert_eq!(second.offset, second_offset);
                assert!(first.instant < second.instant);
            }
            other => panic!("expected a DST fold error for {zone_name}, got {other:?}"),
        }
    }
}

#[test]
fn local_aware_input_uses_projection_zone_and_annotation_can_override_it() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let berlin = DisplayZone::Named("Europe/Berlin");

    let parsed = context
        .parse(
            PresentationKind::TimestampAware,
            "2024-01-15T12:00:00",
            berlin,
        )
        .expect("unambiguous local input");
    assert_eq!(
        parsed,
        PresentationValue::TimestampAware(
            naive(2024, 1, 15, 12, 0, 0, 0).assume_offset(offset(1, 0))
        )
    );

    let annotated = context
        .parse(
            PresentationKind::TimestampAware,
            "2024-01-15T12:00:00[UTC]",
            berlin,
        )
        .expect("bracketed zone overrides fallback zone");
    assert_eq!(
        annotated,
        PresentationValue::TimestampAware(
            naive(2024, 1, 15, 12, 0, 0, 0).assume_offset(UtcOffset::UTC)
        )
    );

    let negative_half_hour = context
        .parse(
            PresentationKind::TimestampAware,
            "2024-01-15T12:00:00-03:30",
            berlin,
        )
        .expect("negative half-hour offset input is exact");
    assert_eq!(
        negative_half_hour,
        PresentationValue::TimestampAware(
            naive(2024, 1, 15, 12, 0, 0, 0).assume_offset(offset(-3, -30))
        )
    );
}

#[test]
fn decimal_text_preserves_scale_and_large_exact_values_round_trip() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let scaled = Decimal::new(1050, 2);
    let formatted = context.format(scaled, DisplayZone::Machine);
    assert_eq!(formatted.text(), "10.50");
    assert_eq!(formatted.canonical(), "10.50");
    let parsed = context
        .parse_decimal(formatted.canonical(), DecimalSpec::UNCONSTRAINED)
        .expect("scaled decimal parses exactly");
    assert_eq!(parsed, scaled);
    assert_eq!(parsed.scale(), 2);

    let raw_28_digit = "1234567890123456789012345678";
    let large = Decimal::from_str_exact(raw_28_digit).expect("28-digit decimal");
    assert_roundtrip(
        &context,
        PresentationValue::Decimal(large),
        DisplayZone::Named("UTC"),
    );
    assert_eq!(
        context.format(large, DisplayZone::Machine).text(),
        raw_28_digit
    );
}

#[test]
fn decimal_grammar_rejects_exponents_grouping_and_noncanonical_shapes() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    for raw in [
        "1e3", "1E-2", "1,000", "1_000", "+1", ".5", "5.", " 1", "1 ", "", "-",
    ] {
        assert!(
            matches!(
                context.parse_decimal(raw, DecimalSpec::UNCONSTRAINED),
                Err(ParseIssue::Syntax {
                    kind: PresentationKind::Decimal,
                    ..
                })
            ),
            "decimal input `{raw}` must be rejected as syntax"
        );
    }
}

#[test]
fn decimal_exactness_rejects_overflow_underflow_and_excess_metadata() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));

    let overflow = context
        .parse_decimal("79228162514264337593543950336", DecimalSpec::UNCONSTRAINED)
        .expect_err("one above rust_decimal's maximum overflows");
    assert!(
        matches!(
            overflow,
            ParseIssue::InexactDecimal {
                failure: DecimalParseFailure::Overflow,
                ..
            }
        ),
        "unexpected overflow classification: {overflow:?}"
    );

    let tiny = format!("0.{}1", "0".repeat(28));
    let underflow = context
        .parse_decimal(&tiny, DecimalSpec::UNCONSTRAINED)
        .expect_err("a nonzero digit below 1e-28 underflows");
    assert!(
        matches!(
            underflow,
            ParseIssue::InexactDecimal {
                failure: DecimalParseFailure::Underflow,
                ..
            }
        ),
        "unexpected underflow classification: {underflow:?}"
    );

    assert_eq!(
        context
            .parse_decimal("1.234", DecimalSpec::scale_only(2))
            .expect_err("scale metadata rejects the third fractional digit"),
        ParseIssue::InexactDecimal {
            input: "1.234".to_owned(),
            failure: DecimalParseFailure::ExcessScale {
                found: 3,
                maximum: 2,
            },
        }
    );

    assert_eq!(
        context
            .parse_decimal("123.45", DecimalSpec::new(Some(4), None))
            .expect_err("precision metadata rejects five significant digits"),
        ParseIssue::InexactDecimal {
            input: "123.45".to_owned(),
            failure: DecimalParseFailure::ExcessPrecision {
                found: 5,
                maximum: 4,
            },
        }
    );
}

#[test]
fn decimal_numeric_precision_scale_enforces_integer_digit_capacity() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let numeric_5_2 = DecimalSpec::new(Some(5), Some(2));

    for raw in [
        "999.99",
        "-999.99",
        "999.9",
        "999",
        "000999.99",
        "0.00",
        "0",
        "0.05",
    ] {
        assert!(
            context.parse_decimal(raw, numeric_5_2).is_ok(),
            "NUMERIC(5, 2) must accept `{raw}`"
        );
    }

    for (raw, found) in [("1000", 6), ("0001000", 6), ("1234.5", 6), ("12345", 7)] {
        assert_eq!(
            context
                .parse_decimal(raw, numeric_5_2)
                .expect_err("integer digits exceed NUMERIC(5, 2) capacity"),
            ParseIssue::InexactDecimal {
                input: raw.to_owned(),
                failure: DecimalParseFailure::ExcessPrecision { found, maximum: 5 },
            }
        );
    }

    assert_eq!(
        context
            .parse_decimal("1.234", numeric_5_2)
            .expect_err("fractional digits still check scale first"),
        ParseIssue::InexactDecimal {
            input: "1.234".to_owned(),
            failure: DecimalParseFailure::ExcessScale {
                found: 3,
                maximum: 2,
            },
        }
    );

    let numeric_2_2 = DecimalSpec::new(Some(2), Some(2));
    for raw in ["0.99", "0.05", "0"] {
        assert!(
            context.parse_decimal(raw, numeric_2_2).is_ok(),
            "NUMERIC(2, 2) must accept `{raw}`"
        );
    }
    for raw in ["1.00", "1"] {
        assert_eq!(
            context
                .parse_decimal(raw, numeric_2_2)
                .expect_err("NUMERIC(2, 2) has no integer-digit capacity"),
            ParseIssue::InexactDecimal {
                input: raw.to_owned(),
                failure: DecimalParseFailure::ExcessPrecision {
                    found: 3,
                    maximum: 2,
                },
            }
        );
    }
}

#[test]
fn decimal_precision_scale_metadata_with_scale_above_precision_stays_total() {
    let context = PresentationContext::with_machine_zone(Some("UTC"));
    let inconsistent = DecimalSpec::new(Some(1), Some(2));

    assert!(
        context.parse_decimal("0.05", inconsistent).is_ok(),
        "leading fractional zeros must not count as integer or precision digits"
    );
    assert_eq!(
        context
            .parse_decimal("0.55", inconsistent)
            .expect_err("two significant fractional digits exceed precision one"),
        ParseIssue::InexactDecimal {
            input: "0.55".to_owned(),
            failure: DecimalParseFailure::ExcessPrecision {
                found: 2,
                maximum: 1,
            },
        }
    );
    assert_eq!(
        context
            .parse_decimal("1", inconsistent)
            .expect_err("integer digits are rejected without integer capacity"),
        ParseIssue::InexactDecimal {
            input: "1".to_owned(),
            failure: DecimalParseFailure::ExcessPrecision {
                found: 3,
                maximum: 1,
            },
        }
    );
}

#[test]
fn unresolvable_machine_zone_renders_utc_with_exact_unavailable_label() {
    let context = PresentationContext::with_machine_zone(None);
    let instant = utc_datetime(2024, 5, 1, 12, 34, 56, 0);

    let formatted = context.format(instant, DisplayZone::Machine);
    assert_eq!(formatted.text(), "2024-05-01 12:34:56 +00:00");
    assert_eq!(formatted.canonical(), "2024-05-01T12:34:56+00:00[UTC]");
    assert_eq!(formatted.zone_label(), Some(MACHINE_ZONE_UNAVAILABLE_LABEL));
    assert!(formatted.is_machine_zone_unavailable());
    assert_eq!(context.machine_zone_label(), MACHINE_ZONE_UNAVAILABLE_LABEL);
}

#[test]
fn named_zone_resolution_is_validated_at_boot_and_invalid_names_are_collected() {
    let mut context = PresentationContext::with_machine_zone(Some("UTC"));
    assert!(
        context
            .validate_zones([
                DisplayZone::Machine,
                DisplayZone::Named("UTC"),
                DisplayZone::Named("Europe/Berlin"),
            ])
            .is_ok()
    );

    let errors = context
        .validate_zones([
            DisplayZone::Named("Not/AZone"),
            DisplayZone::Named("Europe/Berlin"),
            DisplayZone::Named("Also/Missing"),
        ])
        .expect_err("invalid names must fail validation");
    assert_eq!(
        errors
            .iter()
            .map(UnknownDisplayZone::name)
            .collect::<Vec<_>>(),
        vec!["Not/AZone", "Also/Missing"]
    );

    assert!(validate_zone(DisplayZone::Named("Etc/Unknown")).is_err());

    let invalid_zone = DisplayZone::Named("Not/AZone");
    assert!(
        matches!(
            context.parse(
                PresentationKind::TimestampAware,
                "2024-01-15T12:00:00",
                invalid_zone,
            ),
            Err(ParseIssue::UnknownZone { ref zone }) if zone == "Not/AZone"
        ),
        "an invalid fallback zone must not silently parse local input as UTC"
    );

    let formatted = context.format(utc_datetime(2024, 1, 15, 12, 0, 0, 0), invalid_zone);
    assert_eq!(formatted.text(), "2024-01-15 12:00:00 +00:00");
    assert_eq!(
        formatted.zone_label(),
        Some("UTC (unknown zone: Not/AZone)")
    );
}

#[test]
fn unknown_declared_zone_is_boot_assertion_variant() {
    let set =
        BootRegistrationSet::new().with_display_zone(DisplayZone::Named("Not/AZone"), "users.list");
    let errors = check_boot_registrations(&set).expect_err("unknown zone must fail boot");

    assert_eq!(
        errors,
        vec![BootAssertionError::UnknownDisplayZone {
            zone: DisplayZone::Named("Not/AZone"),
            owner: "users.list",
        }]
    );
    assert!(errors[0].to_string().contains("Not/AZone"));
}

#[test]
fn valid_declared_zone_passes_boot_assertion() {
    let set = BootRegistrationSet::new().with_display_zones(
        [
            DisplayZone::Machine,
            DisplayZone::Named("UTC"),
            DisplayZone::Named("Pacific/Chatham"),
        ],
        "users.list",
    );
    assert_eq!(check_boot_registrations(&set), Ok(()));
}

#[test]
fn machine_zone_generation_starts_at_zero_and_policy_is_canonical() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<PresentationContext>();

    let context = PresentationContext::with_machine_zone(Some("UTC"));
    assert_eq!(context.policy(), PresentationPolicy::Canonical);
    assert_eq!(context.generation(), 0);
    context.refresh_machine_zone_with(Some("Europe/Berlin"));
    assert_eq!(context.generation(), 1);
    assert_eq!(context.machine_zone_label(), "Europe/Berlin");
}

struct CaptureSubscriber {
    events: Arc<Mutex<Vec<String>>>,
}

#[derive(Default)]
struct EventVisitor {
    fields: Vec<String>,
}

impl Visit for EventVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.fields.push(format!("{}={value:?}", field.name()));
    }
}

impl Subscriber for CaptureSubscriber {
    fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _span: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _span: &span::Id, _values: &span::Record<'_>) {}

    fn record_follows_from(&self, _span: &span::Id, _follows: &span::Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut visitor = EventVisitor::default();
        event.record(&mut visitor);
        self.events
            .lock()
            .expect("capture lock")
            .push(visitor.fields.join(" "));
    }

    fn enter(&self, _span: &span::Id) {}

    fn exit(&self, _span: &span::Id) {}
}

#[test]
fn machine_zone_unavailable_warning_is_emitted_once() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let subscriber = CaptureSubscriber {
        events: events.clone(),
    };
    let instant = utc_datetime(2024, 5, 1, 12, 0, 0, 0);

    tracing::subscriber::with_default(subscriber, || {
        let context = PresentationContext::with_machine_zone(None);
        for _ in 0..3 {
            let _ = context.format(instant, DisplayZone::Machine);
        }
        context.refresh_machine_zone_with(None);
        let _ = context.format(instant, DisplayZone::Machine);
    });

    let events = events.lock().expect("capture lock");
    assert_eq!(
        events.len(),
        2,
        "one warning per unavailable machine-zone generation: {events:?}"
    );
    assert!(
        events
            .iter()
            .all(|event| event.contains("machine zone unavailable"))
    );
}

use super::zone::MachineZoneResolution;

fn posix_machine_zone_resolution() -> MachineZoneResolution {
    let zone =
        jiff::tz::TimeZone::posix("EST5EDT,M3.2.0/2,M11.1.0/2").expect("valid POSIX TZ string");
    assert!(
        zone.iana_name().is_none(),
        "a POSIX TZ zone carries no IANA name"
    );
    assert!(!zone.is_unknown());
    MachineZoneResolution::from_system_time_zone(Ok(zone))
}

#[test]
fn nameless_posix_machine_zone_classifies_unavailable_and_round_trips() {
    let resolution = posix_machine_zone_resolution();
    assert!(
        matches!(resolution, MachineZoneResolution::Unavailable),
        "a nameless POSIX machine zone must be unavailable, not resolved: {resolution:?}"
    );

    let context = PresentationContext::with_machine_resolution(resolution);
    assert_eq!(context.machine_zone_label(), MACHINE_ZONE_UNAVAILABLE_LABEL);

    let instant = utc_datetime(2024, 5, 1, 12, 34, 56, 0);
    let formatted = context.format(instant, DisplayZone::Machine);
    assert!(formatted.is_machine_zone_unavailable());
    assert_eq!(formatted.zone_label(), Some(MACHINE_ZONE_UNAVAILABLE_LABEL));
    assert_eq!(formatted.text(), "2024-05-01 12:34:56 +00:00");
    assert!(
        formatted.canonical().ends_with("[UTC]"),
        "canonical text must annotate UTC, never Etc/Unknown: {}",
        formatted.canonical()
    );
    assert!(
        !formatted.canonical().contains("Etc/Unknown"),
        "the reserved Etc/Unknown marker must never be emitted"
    );

    assert_roundtrip(
        &context,
        PresentationValue::TimestampAware(instant),
        DisplayZone::Machine,
    );
}

#[test]
fn unknown_time_zone_classifies_unavailable_and_round_trips() {
    let resolution =
        MachineZoneResolution::from_system_time_zone(Ok(jiff::tz::TimeZone::unknown()));
    assert!(
        matches!(resolution, MachineZoneResolution::Unavailable),
        "the reserved unknown zone must be unavailable: {resolution:?}"
    );

    let context = PresentationContext::with_machine_resolution(resolution);
    let instant = utc_datetime(2024, 5, 1, 12, 34, 56, 0);
    let formatted = context.format(instant, DisplayZone::Machine);
    assert!(formatted.is_machine_zone_unavailable());
    assert_eq!(formatted.zone_label(), Some(MACHINE_ZONE_UNAVAILABLE_LABEL));
    assert!(formatted.canonical().ends_with("[UTC]"));

    assert_roundtrip(
        &context,
        PresentationValue::TimestampAware(instant),
        DisplayZone::Machine,
    );
}

#[test]
fn machine_zone_refresh_between_unavailable_and_named_bumps_generation() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let subscriber = CaptureSubscriber {
        events: events.clone(),
    };
    let instant = utc_datetime(2024, 5, 1, 12, 0, 0, 0);

    tracing::subscriber::with_default(subscriber, || {
        let context = PresentationContext::with_machine_resolution(posix_machine_zone_resolution());
        assert_eq!(context.generation(), 0);
        assert_eq!(context.machine_zone_label(), MACHINE_ZONE_UNAVAILABLE_LABEL);
        let _ = context.format(instant, DisplayZone::Machine);
        let _ = context.format(instant, DisplayZone::Machine);

        context.refresh_machine_zone_with(Some("Europe/Berlin"));
        assert_eq!(context.generation(), 1);
        assert_eq!(context.machine_zone_label(), "Europe/Berlin");
        let resolved = context.format(instant, DisplayZone::Machine);
        assert!(!resolved.is_machine_zone_unavailable());
        assert_eq!(resolved.zone_label(), Some("Europe/Berlin"));

        context.refresh_machine_zone_resolution(posix_machine_zone_resolution());
        assert_eq!(context.generation(), 2);
        assert_eq!(context.machine_zone_label(), MACHINE_ZONE_UNAVAILABLE_LABEL);
        let fallback = context.format(instant, DisplayZone::Machine);
        assert!(fallback.is_machine_zone_unavailable());
        assert!(fallback.canonical().ends_with("[UTC]"));
    });

    let events = events.lock().expect("capture lock");
    assert_eq!(
        events.len(),
        2,
        "one warning per unavailable machine-zone generation across refreshes: {events:?}"
    );
    assert!(
        events
            .iter()
            .all(|event| event.contains("machine zone unavailable"))
    );
}

#[test]
fn etc_unknown_named_zone_fails_validation_and_boot_assertion() {
    assert!(
        validate_zone(DisplayZone::Named("Etc/Unknown")).is_err(),
        "the reserved Etc/Unknown marker is not a declared civil-time zone"
    );

    let set = BootRegistrationSet::new()
        .with_display_zone(DisplayZone::Named("Etc/Unknown"), "users.list");
    let errors = check_boot_registrations(&set).expect_err("Etc/Unknown must fail boot");
    assert_eq!(
        errors,
        vec![BootAssertionError::UnknownDisplayZone {
            zone: DisplayZone::Named("Etc/Unknown"),
            owner: "users.list",
        }]
    );
}
