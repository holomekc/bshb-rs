//! Controller timestamps (milliseconds since the epoch) as RFC 3339 UTC text.

use serde_json::Value;

use crate::states::as_number;

/// `millis` (milliseconds since the epoch, number or numeric text) as RFC 3339 UTC, e.g.
/// `2026-12-21T03:30:00Z`; milliseconds are only written when not zero. `null` for anything
/// else (missing, negative, not finite, beyond year 9999).
pub(crate) fn rfc3339(millis: Option<&Value>) -> Value {
    millis
        .and_then(as_number)
        .and_then(format)
        .map_or(Value::Null, Value::String)
}

/// Last millisecond of 9999-12-31 (four-digit years only).
const MAX_MILLIS: f64 = 253_402_300_799_999.0;

fn format(millis: f64) -> Option<String> {
    if !(0.0..=MAX_MILLIS).contains(&millis) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "checked to be within 0..=MAX_MILLIS"
    )]
    let millis = millis.floor() as u64;
    let (seconds, fraction) = (millis / 1000, millis % 1000);
    let (days, day_seconds) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = civil_from_days(days);
    let (hour, minute, second) = (day_seconds / 3600, day_seconds / 60 % 60, day_seconds % 60);
    let date = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}");
    Some(if fraction == 0 {
        format!("{date}Z")
    } else {
        format!("{date}.{fraction:03}Z")
    })
}

/// Milliseconds since the epoch of an ISO 8601 date-time such as `2026-12-21T10:00:00.123Z`;
/// fractions of any length, `Z`, `±HH:MM` or no zone (UTC). `None` for anything else or a time
/// before 1970.
pub(crate) fn parse_millis(text: &str) -> Option<u64> {
    let (date, rest) = text.split_once('T')?;
    let mut date = date.splitn(3, '-');
    let year = digits(date.next()?, 4)?;
    let month = digits(date.next()?, 2).filter(|m| (1..=12).contains(m))?;
    let day = digits(date.next()?, 2).filter(|d| (1..=days_in_month(year, month)).contains(d))?;
    let (time, offset_minutes) = split_zone(rest)?;
    let (clock, fraction) = time.split_once('.').unwrap_or((time, ""));
    let mut clock = clock.splitn(3, ':');
    let hour = digits(clock.next()?, 2).filter(|h| *h < 24)?;
    let minute = digits(clock.next()?, 2).filter(|m| *m < 60)?;
    let second = digits(clock.next()?, 2).filter(|s| *s < 60)?;
    let millis = fraction_millis(fraction)?;
    let signed = |n: u64| i64::try_from(n).ok();
    let days = days_from_civil(signed(year)?, signed(month)?, signed(day)?);
    let seconds = days * 86_400 + signed(hour * 3600 + minute * 60 + second)? - offset_minutes * 60;
    u64::try_from(seconds)
        .ok()?
        .checked_mul(1000)?
        .checked_add(millis)
}

/// The clock text and the zone offset in minutes (`Z` or none = 0).
fn split_zone(rest: &str) -> Option<(&str, i64)> {
    if let Some(time) = rest.strip_suffix('Z') {
        return Some((time, 0));
    }
    let Some(at) = rest.rfind(['+', '-']) else {
        return Some((rest, 0));
    };
    let (time, zone) = rest.split_at(at);
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    let (hours, minutes) = zone.get(1..)?.split_once(':')?;
    let hours = i64::try_from(digits(hours, 2)?).ok()?;
    let minutes = i64::try_from(digits(minutes, 2)?).ok()?;
    Some((time, sign * (hours * 60 + minutes)))
}

/// Milliseconds of a fraction of a second (`""` = 0, extra digits are cut).
fn fraction_millis(fraction: &str) -> Option<u64> {
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let padded = format!("{fraction:0<3}");
    padded.get(..3)?.parse().ok()
}

/// A number of exactly `len` ASCII digits.
fn digits(text: &str, len: usize) -> Option<u64> {
    (text.len() == len && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

fn days_in_month(year: u64, month: u64) -> u64 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a date from 0000-03-01 on (H. Hinnant's `days_from_civil`); may be
/// negative before 1970.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `(year, month, day)` of `days` since 1970-01-01 (proleptic Gregorian calendar, H. Hinnant's
/// `civil_from_days`, shifted to eras starting on 0000-03-01).
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(v: &Value) -> Value {
        rfc3339(Some(v))
    }

    #[test]
    fn epoch_millis_become_utc_text() {
        assert_eq!(text(&json!(0)), json!("1970-01-01T00:00:00Z"));
        assert_eq!(
            text(&json!(1_797_823_800_000_u64)),
            json!("2026-12-21T03:30:00Z")
        );
        assert_eq!(
            text(&json!(1_709_251_199_000_u64)),
            json!("2024-02-29T23:59:59Z")
        );
        assert_eq!(
            text(&json!(951_868_800_000_u64)),
            json!("2000-03-01T00:00:00Z")
        );
        assert_eq!(
            text(&json!(1_797_823_800_123_u64)),
            json!("2026-12-21T03:30:00.123Z")
        );
        assert_eq!(text(&json!("1797823800000")), json!("2026-12-21T03:30:00Z"));
        assert_eq!(
            text(&json!(1_797_823_800_000.4)),
            json!("2026-12-21T03:30:00Z")
        );
    }

    #[test]
    fn invalid_millis_become_null() {
        assert_eq!(rfc3339(None), Value::Null);
        for v in [
            json!(-1),
            json!("soon"),
            json!(null),
            json!(true),
            json!(1e300),
        ] {
            assert_eq!(text(&v), Value::Null, "{v}");
        }
    }
}
