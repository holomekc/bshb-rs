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
