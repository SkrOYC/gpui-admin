//! Temporal formatting and parsing built directly from `time` components.

use jiff::tz::{AmbiguousOffset, Offset as JiffOffset};
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use super::error::{AmbiguousLocalTimeChoice, ParseIssue};
use super::types::{FormattedValue, PresentationKind};
use super::zone::ZoneResolution;

fn syntax(kind: PresentationKind, input: &str, detail: &'static str) -> ParseIssue {
    ParseIssue::Syntax {
        kind,
        input: input.to_owned(),
        detail,
    }
}

fn out_of_range(kind: PresentationKind, input: &str) -> ParseIssue {
    ParseIssue::OutOfRange {
        kind,
        input: input.to_owned(),
    }
}

fn padded_year(year: i32) -> String {
    if year < 0 {
        format!("-{:04}", year.unsigned_abs())
    } else {
        format!("{year:04}")
    }
}

fn format_date_components(year: i32, month: i32, day: i32) -> String {
    format!("{}-{month:02}-{day:02}", padded_year(year))
}

fn fraction_suffix(nanosecond: u32) -> String {
    if nanosecond == 0 {
        return String::new();
    }
    let mut digits = format!("{nanosecond:09}");
    while digits.ends_with('0') {
        digits.pop();
    }
    format!(".{digits}")
}

fn format_time_components(hour: u32, minute: u32, second: u32, nanosecond: u32) -> String {
    format!(
        "{hour:02}:{minute:02}:{second:02}{}",
        fraction_suffix(nanosecond)
    )
}

#[derive(Clone, Copy, Debug)]
struct CivilParts {
    year: i32,
    month: i32,
    day: i32,
    hour: u32,
    minute: u32,
    second: u32,
    nanosecond: u32,
}

fn format_naive_components(parts: CivilParts, separator: char) -> String {
    format!(
        "{}{}{}",
        format_date_components(parts.year, parts.month, parts.day),
        separator,
        format_time_components(parts.hour, parts.minute, parts.second, parts.nanosecond)
    )
}

pub(crate) fn format_date_value(value: Date) -> String {
    format_date_components(
        value.year(),
        i32::from(u8::from(value.month())),
        i32::from(value.day()),
    )
}

pub(crate) fn format_time_value(value: Time) -> String {
    format_time_components(
        u32::from(value.hour()),
        u32::from(value.minute()),
        u32::from(value.second()),
        value.nanosecond(),
    )
}

pub(crate) fn format_naive_value(value: PrimitiveDateTime, separator: char) -> String {
    let date = value.date();
    let time = value.time();
    format_naive_components(
        CivilParts {
            year: date.year(),
            month: i32::from(u8::from(date.month())),
            day: i32::from(date.day()),
            hour: u32::from(time.hour()),
            minute: u32::from(time.minute()),
            second: u32::from(time.second()),
            nanosecond: time.nanosecond(),
        },
        separator,
    )
}

fn format_jiff_datetime(value: jiff::civil::DateTime, separator: char) -> String {
    format_naive_components(
        CivilParts {
            year: i32::from(value.year()),
            month: i32::from(value.month()),
            day: i32::from(value.day()),
            hour: u32::from(value.hour().cast_unsigned()),
            minute: u32::from(value.minute().cast_unsigned()),
            second: u32::from(value.second().cast_unsigned()),
            nanosecond: value.subsec_nanosecond().cast_unsigned(),
        },
        separator,
    )
}

fn format_offset_seconds(total_seconds: i32) -> String {
    let sign = if total_seconds < 0 { '-' } else { '+' };
    let magnitude = total_seconds.unsigned_abs();
    let hours = magnitude / 3_600;
    let minutes = (magnitude % 3_600) / 60;
    let seconds = magnitude % 60;
    if seconds == 0 {
        format!("{sign}{hours:02}:{minutes:02}")
    } else {
        // Historical IANA entries can carry whole-second offsets. RFC 9557's
        // common form is minute precision, but dropping those seconds would
        // lose the instant on round-trip, so they are printed only when needed.
        format!("{sign}{hours:02}:{minutes:02}:{seconds:02}")
    }
}

fn timestamp_from_offset_datetime(value: OffsetDateTime) -> Option<jiff::Timestamp> {
    jiff::Timestamp::from_nanosecond(value.unix_timestamp_nanos()).ok()
}

/// Last-resort total formatter for values outside the private zone engine's
/// instant range. The ranges are designed to overlap, so this path is not
/// expected in practice; it exists so formatting can never panic. The explicit
/// offset keeps the canonical instant exact even when conversion into the
/// presentation zone is outside the engine's civil-time range.
fn format_in_original_offset(value: OffsetDateTime, resolution: &ZoneResolution) -> FormattedValue {
    let naive = PrimitiveDateTime::new(value.date(), value.time());
    let offset = format_offset_seconds(value.offset().whole_seconds());
    let display = format!("{} {offset}", format_naive_value(naive, ' '));
    let canonical = format!(
        "{}{offset}[{}]",
        format_naive_value(naive, 'T'),
        resolution.canonical_name
    );
    FormattedValue::new(
        display,
        canonical,
        Some(resolution.label.clone()),
        resolution.machine_unavailable,
    )
}

/// Formats an aware instant in an already-resolved presentation zone.
pub(crate) fn format_timestamp_aware_value(
    value: OffsetDateTime,
    resolution: &ZoneResolution,
) -> FormattedValue {
    let Some(timestamp) = timestamp_from_offset_datetime(value) else {
        return format_in_original_offset(value, resolution);
    };

    let local = resolution.zone.to_datetime(timestamp);
    let offset = resolution.zone.to_offset(timestamp);
    let offset_text = format_offset_seconds(offset.seconds());
    let local_display = format_jiff_datetime(local, ' ');
    let local_canonical = format_jiff_datetime(local, 'T');
    let text = format!("{local_display} {offset_text}");
    let canonical = format!(
        "{local_canonical}{offset_text}[{}]",
        resolution.canonical_name
    );

    FormattedValue::new(
        text,
        canonical,
        Some(resolution.label.clone()),
        resolution.machine_unavailable,
    )
}

fn fixed_digits(bytes: &[u8], start: usize, len: usize) -> Option<u32> {
    let end = start.checked_add(len)?;
    if end > bytes.len() {
        return None;
    }
    let mut value = 0_u32;
    for byte in &bytes[start..end] {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value * 10 + u32::from(byte - b'0');
    }
    Some(value)
}

fn parse_date_prefix(bytes: &[u8]) -> Option<(Date, usize)> {
    let negative = bytes.first() == Some(&b'-');
    let start = usize::from(negative);
    let len = start + 10;
    if bytes.len() < len {
        return None;
    }
    if bytes.get(start + 4) != Some(&b'-') || bytes.get(start + 7) != Some(&b'-') {
        return None;
    }
    let year_digits = fixed_digits(bytes, start, 4)?;
    if negative && year_digits == 0 {
        return None;
    }
    let year = if negative {
        -i32::try_from(year_digits).ok()?
    } else {
        i32::try_from(year_digits).ok()?
    };
    let month = u8::try_from(fixed_digits(bytes, start + 5, 2)?).ok()?;
    let day = u8::try_from(fixed_digits(bytes, start + 8, 2)?).ok()?;
    let date = Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()?;
    Some((date, len))
}

fn parse_time_prefix(bytes: &[u8]) -> Option<(Time, usize)> {
    if bytes.len() < 8 || bytes.get(2) != Some(&b':') || bytes.get(5) != Some(&b':') {
        return None;
    }
    let hour = u8::try_from(fixed_digits(bytes, 0, 2)?).ok()?;
    let minute = u8::try_from(fixed_digits(bytes, 3, 2)?).ok()?;
    let second = u8::try_from(fixed_digits(bytes, 6, 2)?).ok()?;

    let mut consumed = 8;
    let mut nanosecond = 0_u32;
    if bytes.get(consumed) == Some(&b'.') {
        consumed += 1;
        let fraction_start = consumed;
        while bytes.get(consumed).is_some_and(u8::is_ascii_digit) {
            consumed += 1;
        }
        let fraction_len = consumed - fraction_start;
        if fraction_len == 0 || fraction_len > 9 {
            return None;
        }
        for index in 0..9 {
            let digit = if index < fraction_len {
                u32::from(bytes[fraction_start + index] - b'0')
            } else {
                0
            };
            nanosecond = nanosecond * 10 + digit;
        }
    }

    let time = Time::from_hms_nano(hour, minute, second, nanosecond).ok()?;
    Some((time, consumed))
}

fn parse_naive_prefix(bytes: &[u8]) -> Option<(PrimitiveDateTime, usize)> {
    let (date, date_len) = parse_date_prefix(bytes)?;
    let separator = bytes.get(date_len)?;
    if *separator != b'T' && *separator != b' ' {
        return None;
    }
    let time_start = date_len + 1;
    let (time, time_len) = parse_time_prefix(bytes.get(time_start..)?)?;
    Some((PrimitiveDateTime::new(date, time), time_start + time_len))
}

fn parse_offset_suffix(bytes: &[u8]) -> Option<UtcOffset> {
    if bytes == b"Z" {
        return Some(UtcOffset::UTC);
    }
    if bytes.len() != 6 && bytes.len() != 9 {
        return None;
    }
    let negative = match bytes.first()? {
        b'+' => false,
        b'-' => true,
        _ => return None,
    };
    if bytes.get(3) != Some(&b':') {
        return None;
    }
    if bytes.len() == 9 && bytes.get(6) != Some(&b':') {
        return None;
    }
    let hour = i32::try_from(fixed_digits(bytes, 1, 2)?).ok()?;
    let minute = i32::try_from(fixed_digits(bytes, 4, 2)?).ok()?;
    let second = if bytes.len() == 9 {
        i32::try_from(fixed_digits(bytes, 7, 2)?).ok()?
    } else {
        0
    };
    if minute > 59 || second > 59 {
        return None;
    }
    let sign = if negative { -1 } else { 1 };
    let hour = i8::try_from(sign * hour).ok()?;
    let minute = i8::try_from(sign * minute).ok()?;
    let second = i8::try_from(sign * second).ok()?;
    UtcOffset::from_hms(hour, minute, second).ok()
}

fn remainder_is_zone_or_offset(bytes: &[u8]) -> bool {
    parse_offset_suffix(bytes).is_some()
}

fn strip_zone_annotation(raw: &str) -> Result<(&str, Option<&str>), ()> {
    if raw.ends_with(']') {
        let Some(open) = raw.rfind('[') else {
            return Err(());
        };
        let prefix = &raw[..open];
        let zone = &raw[open + 1..raw.len() - 1];
        if zone.is_empty()
            || zone.contains('[')
            || zone.contains(']')
            || prefix.contains('[')
            || prefix.contains(']')
        {
            return Err(());
        }
        Ok((prefix, Some(zone)))
    } else if raw.contains('[') || raw.contains(']') {
        Err(())
    } else {
        Ok((raw, None))
    }
}

fn exact_date_body(bytes: &[u8]) -> Option<Date> {
    let (date, consumed) = parse_date_prefix(bytes)?;
    (consumed == bytes.len()).then_some(date)
}

fn exact_time_body(bytes: &[u8]) -> Option<Time> {
    let (time, consumed) = parse_time_prefix(bytes)?;
    (consumed == bytes.len()).then_some(time)
}

fn exact_naive_body(bytes: &[u8]) -> Option<PrimitiveDateTime> {
    let (value, consumed) = parse_naive_prefix(bytes)?;
    (consumed == bytes.len()).then_some(value)
}

/// Parses a calendar date without consulting any zone.
pub(crate) fn parse_date_value(raw: &str) -> Result<Date, ParseIssue> {
    let kind = PresentationKind::Date;
    let (body, annotation) =
        strip_zone_annotation(raw).map_err(|()| syntax(kind, raw, "malformed zone annotation"))?;
    let bytes = body.as_bytes();

    if let Some(date) = exact_date_body(bytes) {
        return if annotation.is_some() {
            Err(ParseIssue::OffsetOnNaive {
                kind,
                input: raw.to_owned(),
            })
        } else {
            Ok(date)
        };
    }
    if annotation.is_some() {
        return Err(syntax(kind, raw, "invalid date before zone annotation"));
    }

    let Some((_date, consumed)) = parse_date_prefix(bytes) else {
        return Err(syntax(kind, raw, "expected YYYY-MM-DD"));
    };
    let remainder = &bytes[consumed..];
    if remainder_is_zone_or_offset(remainder) {
        return Err(ParseIssue::OffsetOnNaive {
            kind,
            input: raw.to_owned(),
        });
    }
    Err(syntax(kind, raw, "unexpected trailing input"))
}

/// Parses a wall-clock time without consulting any zone.
pub(crate) fn parse_time_value(raw: &str) -> Result<Time, ParseIssue> {
    let kind = PresentationKind::Time;
    let (body, annotation) =
        strip_zone_annotation(raw).map_err(|()| syntax(kind, raw, "malformed zone annotation"))?;
    let bytes = body.as_bytes();

    if let Some(time) = exact_time_body(bytes) {
        return if annotation.is_some() {
            Err(ParseIssue::OffsetOnNaive {
                kind,
                input: raw.to_owned(),
            })
        } else {
            Ok(time)
        };
    }
    if annotation.is_some() {
        return Err(syntax(kind, raw, "invalid time before zone annotation"));
    }

    let Some((_time, consumed)) = parse_time_prefix(bytes) else {
        return Err(syntax(
            kind,
            raw,
            "expected HH:MM:SS with an optional fraction",
        ));
    };
    let remainder = &bytes[consumed..];
    if remainder_is_zone_or_offset(remainder) {
        return Err(ParseIssue::OffsetOnNaive {
            kind,
            input: raw.to_owned(),
        });
    }
    Err(syntax(kind, raw, "unexpected trailing input"))
}

/// Parses a naive timestamp without consulting any zone.
pub(crate) fn parse_timestamp_naive_value(raw: &str) -> Result<PrimitiveDateTime, ParseIssue> {
    let kind = PresentationKind::TimestampNaive;
    let (body, annotation) =
        strip_zone_annotation(raw).map_err(|()| syntax(kind, raw, "malformed zone annotation"))?;
    let bytes = body.as_bytes();

    if let Some(value) = exact_naive_body(bytes) {
        return if annotation.is_some() {
            Err(ParseIssue::OffsetOnNaive {
                kind,
                input: raw.to_owned(),
            })
        } else {
            Ok(value)
        };
    }
    if annotation.is_some() {
        return Err(syntax(
            kind,
            raw,
            "invalid naive timestamp before zone annotation",
        ));
    }

    let Some((_value, consumed)) = parse_naive_prefix(bytes) else {
        return Err(syntax(
            kind,
            raw,
            "expected YYYY-MM-DD HH:MM:SS with an optional fraction",
        ));
    };
    let remainder = &bytes[consumed..];
    if remainder_is_zone_or_offset(remainder) {
        return Err(ParseIssue::OffsetOnNaive {
            kind,
            input: raw.to_owned(),
        });
    }
    Err(syntax(kind, raw, "unexpected trailing input"))
}

fn primitive_to_jiff(value: PrimitiveDateTime) -> Option<jiff::civil::DateTime> {
    let date = value.date();
    let time = value.time();
    jiff::civil::DateTime::new(
        i16::try_from(date.year()).ok()?,
        i8::try_from(u8::from(date.month())).ok()?,
        i8::try_from(date.day()).ok()?,
        i8::try_from(time.hour()).ok()?,
        i8::try_from(time.minute()).ok()?,
        i8::try_from(time.second()).ok()?,
        i32::try_from(time.nanosecond()).ok()?,
    )
    .ok()
}

fn jiff_offset_to_time(offset: JiffOffset) -> Option<UtcOffset> {
    let total = offset.seconds();
    let negative = total < 0;
    let magnitude = total.unsigned_abs();
    let hours = i32::try_from(magnitude / 3_600).ok()?;
    let minutes = i32::try_from((magnitude % 3_600) / 60).ok()?;
    let seconds = i32::try_from(magnitude % 60).ok()?;
    let sign = if negative { -1 } else { 1 };
    UtcOffset::from_hms(
        i8::try_from(sign * hours).ok()?,
        i8::try_from(sign * minutes).ok()?,
        i8::try_from(sign * seconds).ok()?,
    )
    .ok()
}

fn exact_local_choice(
    local: PrimitiveDateTime,
    offset: JiffOffset,
) -> Option<AmbiguousLocalTimeChoice> {
    let time_offset = jiff_offset_to_time(offset)?;
    Some(AmbiguousLocalTimeChoice {
        offset: time_offset,
        instant: local.assume_offset(time_offset),
    })
}

/// Parses aware input in `fallback_zone`, or in an explicit bracketed RFC 9557
/// zone annotation when one is present.
pub(crate) fn parse_timestamp_aware_value(
    raw: &str,
    fallback_zone: &ZoneResolution,
) -> Result<OffsetDateTime, ParseIssue> {
    let kind = PresentationKind::TimestampAware;
    let (body, annotation) =
        strip_zone_annotation(raw).map_err(|()| syntax(kind, raw, "malformed zone annotation"))?;
    let bytes = body.as_bytes();
    let Some((local, consumed)) = parse_naive_prefix(bytes) else {
        return Err(syntax(
            kind,
            raw,
            "expected an ISO date-time, optional offset, and optional bracketed zone",
        ));
    };
    let mut remainder = &bytes[consumed..];
    // Cell text follows the companion table and separates the local time from
    // its always-visible offset with one space. Canonical RFC 9557 text omits
    // that space. Both are Operator-entered representations of the same aware
    // instant, so exactly one optional ASCII space is accepted here.
    if remainder.first() == Some(&b' ') {
        remainder = &remainder[1..];
        if remainder.is_empty() {
            return Err(syntax(kind, raw, "unexpected trailing input"));
        }
    }
    let explicit_offset = if remainder.is_empty() {
        None
    } else {
        Some(parse_offset_suffix(remainder).ok_or_else(|| {
            syntax(
                kind,
                raw,
                "expected Z or a numeric offset in +HH:MM/-HH:MM form",
            )
        })?)
    };

    let resolution = match annotation {
        Some(name) => ZoneResolution::named_ref(name).map_err(|()| ParseIssue::UnknownZone {
            zone: name.to_owned(),
        })?,
        None => fallback_zone.clone(),
    };

    if let Some(offset) = explicit_offset {
        // An explicit offset (including Z) already denotes one exact instant.
        // In particular, it is the operator's disambiguating choice inside a
        // fold, so no zone-database compatibility heuristic may run here.
        return Ok(local.assume_offset(offset));
    }

    let Some(civil) = primitive_to_jiff(local) else {
        return Err(out_of_range(kind, raw));
    };
    let ambiguous = resolution.zone.to_ambiguous_timestamp(civil);
    match ambiguous.offset() {
        AmbiguousOffset::Unambiguous { offset } => {
            let Some(choice) = exact_local_choice(local, offset) else {
                return Err(out_of_range(kind, raw));
            };
            Ok(choice.instant)
        }
        AmbiguousOffset::Gap { before, after } => {
            let (Some(before), Some(after)) =
                (jiff_offset_to_time(before), jiff_offset_to_time(after))
            else {
                return Err(out_of_range(kind, raw));
            };
            Err(ParseIssue::NonexistentLocalTime {
                input: local,
                zone: resolution.label,
                before,
                after,
            })
        }
        AmbiguousOffset::Fold { before, after } => {
            let (Some(first), Some(second)) = (
                exact_local_choice(local, before),
                exact_local_choice(local, after),
            ) else {
                return Err(out_of_range(kind, raw));
            };
            Err(ParseIssue::AmbiguousLocalTime {
                input: local,
                zone: resolution.label,
                first,
                second,
            })
        }
    }
}
