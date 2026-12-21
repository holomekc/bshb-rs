//! Room climate schedules (`/schedule/<device id>`): which documents consumers read and the
//! next switch point after "now" in the controller's time zone.

use std::sync::LazyLock;

use jiff::Timestamp;
use jiff::civil::{Date, Weekday};
use jiff::tz::{TimeZone, TimeZoneDatabase};
use serde_json::Value;

use super::heating::{SERVICE, has_service};
use super::text;
use crate::model::encode_segment;

/// Days searched for the next switch point: a whole week plus the rest of today and a spare
/// day for daylight saving shifts.
const SEARCH_DAYS: usize = 9;

/// Minutes of a day; `startTimeMinutes` outside `0..MINUTES_PER_DAY` are ignored.
const MINUTES_PER_DAY: i64 = 24 * 60;

/// The time zone data compiled into the crate (never the system's).
static TIME_ZONES: LazyLock<TimeZoneDatabase> = LazyLock::new(TimeZoneDatabase::bundled);

/// Path of the active schedule of a room climate control (relative to `/smarthome`).
pub(crate) fn schedule_path(device_id: &str) -> String {
    format!("/schedule/{}", encode_segment(device_id))
}

/// Per-device REST resources (GET, relative to `/smarthome`) the system layer reads besides
/// [`system_sources`](super::system_sources): the active schedule of every device with a
/// `RoomClimateControl` service. Insert them with
/// [`SystemStates::insert_source`](super::SystemStates::insert_source) like the static sources
/// (same status rules); they are not live: re-read them periodically and after
/// [`device_source_after`].
pub fn device_sources(devices: &[Value]) -> Vec<String> {
    devices
        .iter()
        .filter(|d| has_service(d, SERVICE))
        .filter_map(|d| text(d, "id"))
        .map(schedule_path)
        .collect()
}

/// The per-device path to re-read after the long-poll result `event`: a `RoomClimateControl`
/// change may switch the active schedule.
pub fn device_source_after(event: &Value) -> Option<String> {
    let service_data = text(event, "@type") == Some("DeviceServiceData");
    (service_data && text(event, "id") == Some(SERVICE))
        .then(|| text(event, "deviceId"))
        .flatten()
        .map(schedule_path)
}

/// The first switch point of `schedule` (a `scheduleData` document) strictly after
/// `now_millis`, in milliseconds since the epoch. Switch points are local minutes of a
/// weekday in `time_zone` (IANA name; missing or unknown → UTC).
pub(crate) fn next_switch_point(
    schedule: &Value,
    time_zone: Option<&str>,
    now_millis: i64,
) -> Option<i64> {
    let profiles = schedule.get("profiles").and_then(Value::as_array)?;
    let zone = time_zone
        .and_then(|name| TIME_ZONES.get(name).ok())
        .unwrap_or(TimeZone::UTC);
    let now = Timestamp::from_millisecond(now_millis).ok()?;
    let mut date = zone.to_datetime(now).date();
    for _ in 0..SEARCH_DAYS {
        let day = day_name(date.weekday());
        let next = profiles
            .iter()
            .filter(|p| text(p, "day") == Some(day))
            .filter_map(|p| p.get("switchPoints").and_then(Value::as_array))
            .flatten()
            .filter_map(|point| point.get("startTimeMinutes").and_then(Value::as_i64))
            .filter_map(|minutes| local_instant(&zone, date, minutes))
            .filter(|at| *at > now)
            .min();
        if let Some(next) = next {
            return Some(next.as_millisecond());
        }
        date = date.tomorrow().ok()?;
    }
    None
}

/// The instant of `minutes` after local midnight of `date`. Clock times skipped by a daylight
/// saving switch move forward by the gap, repeated ones take their first occurrence.
fn local_instant(zone: &TimeZone, date: Date, minutes: i64) -> Option<Timestamp> {
    if !(0..MINUTES_PER_DAY).contains(&minutes) {
        return None;
    }
    let hour = i8::try_from(minutes / 60).ok()?;
    let minute = i8::try_from(minutes % 60).ok()?;
    zone.to_timestamp(date.at(hour, minute, 0, 0)).ok()
}

/// The `day` of a schedule profile.
fn day_name(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Monday => "MONDAY",
        Weekday::Tuesday => "TUESDAY",
        Weekday::Wednesday => "WEDNESDAY",
        Weekday::Thursday => "THURSDAY",
        Weekday::Friday => "FRIDAY",
        Weekday::Saturday => "SATURDAY",
        Weekday::Sunday => "SUNDAY",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::system::time::parse_millis;

    fn millis(text: &str) -> i64 {
        parse_millis(text)
            .and_then(|m| i64::try_from(m).ok())
            .expect("valid time")
    }

    fn at(next: Option<i64>) -> String {
        crate::system::time::rfc3339(next.map(serde_json::Value::from).as_ref())
            .as_str()
            .unwrap_or("none")
            .to_owned()
    }

    const DAYS: [&str; 7] = [
        "MONDAY",
        "TUESDAY",
        "WEDNESDAY",
        "THURSDAY",
        "FRIDAY",
        "SATURDAY",
        "SUNDAY",
    ];

    /// A schedule with the same switch points (`startTimeMinutes`) on every day.
    fn every_day(minutes: &[i64]) -> Value {
        let profiles: Vec<Value> = DAYS
            .iter()
            .map(|day| {
                let points: Vec<Value> = minutes
                    .iter()
                    .map(|m| json!({"startTimeMinutes": m, "value": {"@type": "temperatureSwitchPointValue", "temperature": 17.0}}))
                    .collect();
                json!({"day": day, "switchPoints": points})
            })
            .collect();
        json!({"@type": "scheduleData", "id": "s1", "name": "Away", "profiles": profiles,
            "attributeExtensionMap": {"ScheduleType": "CUSTOM", "ClimateRoomControlMode": "HEATING"}})
    }

    fn one_day(day: &str, minutes: i64) -> Value {
        json!({"@type": "scheduleData", "profiles": [
            {"day": day, "switchPoints": [{"startTimeMinutes": minutes}]}
        ]})
    }

    const BERLIN: Option<&str> = Some("Europe/Berlin");

    #[test]
    fn flat_schedule_switches_at_local_midnight() {
        // Monday 11:00 CET → Tuesday 00:00 CET
        let now = millis("2026-12-21T10:00:00Z");
        assert_eq!(
            at(next_switch_point(&every_day(&[0]), BERLIN, now)),
            "2026-12-21T23:00:00Z"
        );
    }

    #[test]
    fn next_point_of_the_same_day() {
        let now = millis("2026-12-21T10:00:00Z");
        let schedule = every_day(&[360, 1320, 600]);
        // 22:00 CET, unsorted points
        assert_eq!(
            at(next_switch_point(&schedule, BERLIN, now)),
            "2026-12-21T21:00:00Z"
        );
    }

    #[test]
    fn a_point_exactly_now_has_passed() {
        // Monday 06:00 CET
        let now = millis("2026-12-21T05:00:00Z");
        assert_eq!(
            at(next_switch_point(&every_day(&[360, 1320]), BERLIN, now)),
            "2026-12-21T21:00:00Z"
        );
        assert_eq!(
            at(next_switch_point(&every_day(&[360, 1320]), BERLIN, now - 1)),
            "2026-12-21T05:00:00Z"
        );
    }

    #[test]
    fn wraps_into_next_week() {
        // only Monday 06:00; now Monday 07:00 CET → next Monday
        let now = millis("2026-12-21T06:00:00Z");
        assert_eq!(
            at(next_switch_point(&one_day("MONDAY", 360), BERLIN, now)),
            "2026-12-28T05:00:00Z"
        );
        // a single point exactly now → one week later
        let now = millis("2026-12-21T05:00:00Z");
        assert_eq!(
            at(next_switch_point(&one_day("MONDAY", 360), BERLIN, now)),
            "2026-12-28T05:00:00Z"
        );
    }

    #[test]
    fn daylight_saving_switches() {
        // Saturday 23:00 CET; Sunday 06:00 is already CEST (+02:00)
        let now = millis("2026-03-28T22:00:00Z");
        assert_eq!(
            at(next_switch_point(&one_day("SUNDAY", 360), BERLIN, now)),
            "2026-03-29T04:00:00Z"
        );
        // flat schedule: Monday 00:00 CEST
        let now = millis("2026-03-29T12:00:00Z");
        assert_eq!(
            at(next_switch_point(&every_day(&[0]), BERLIN, now)),
            "2026-03-29T22:00:00Z"
        );
        // 02:30 does not exist that night: the clock reads 03:30 CEST then
        let now = millis("2026-03-28T22:00:00Z");
        assert_eq!(
            at(next_switch_point(&one_day("SUNDAY", 150), BERLIN, now)),
            "2026-03-29T01:30:00Z"
        );
        // back to CET: Sunday 06:00 CET
        let now = millis("2026-10-24T20:00:00Z");
        assert_eq!(
            at(next_switch_point(&one_day("SUNDAY", 360), BERLIN, now)),
            "2026-10-25T05:00:00Z"
        );
    }

    #[test]
    fn time_zone_falls_back_to_utc() {
        let now = millis("2026-12-21T10:00:00Z");
        for zone in [None, Some("Mars/Olympus"), Some("")] {
            assert_eq!(
                at(next_switch_point(&every_day(&[0]), zone, now)),
                "2026-12-22T00:00:00Z",
                "{zone:?}"
            );
        }
        assert_eq!(
            at(next_switch_point(
                &every_day(&[0]),
                Some("America/New_York"),
                now
            )),
            "2026-12-22T05:00:00Z"
        );
        // the local weekday counts: Monday 20:00 EST is already Tuesday in UTC
        let now = millis("2026-12-22T01:00:00Z");
        assert_eq!(
            at(next_switch_point(
                &one_day("MONDAY", 1320),
                Some("America/New_York"),
                now
            )),
            "2026-12-22T03:00:00Z"
        );
    }

    #[test]
    fn nothing_to_switch_to() {
        let now = millis("2026-12-21T10:00:00Z");
        for doc in [
            json!({}),
            json!(null),
            json!({"profiles": []}),
            json!({"profiles": [{"day": "MONDAY", "switchPoints": []}]}),
            json!({"profiles": [{"day": "SOMEDAY", "switchPoints": [{"startTimeMinutes": 0}]}]}),
            json!({"profiles": [{"day": "MONDAY", "switchPoints": [
                {"startTimeMinutes": -1}, {"startTimeMinutes": 1440}, {"startTimeMinutes": "x"}, {}
            ]}]}),
        ] {
            assert_eq!(next_switch_point(&doc, BERLIN, now), None, "{doc}");
        }
    }

    #[test]
    fn paths_of_room_climate_controls() {
        let devices = vec![
            json!({"id": "roomClimateControl_hz_1", "deviceServiceIds": ["RoomClimateControl"]}),
            json!({"id": "plug", "deviceServiceIds": ["PowerSwitch"]}),
            json!({"id": "a b", "deviceServiceIds": ["RoomClimateControl"]}),
            json!({"deviceServiceIds": ["RoomClimateControl"]}),
        ];
        assert_eq!(
            device_sources(&devices),
            ["/schedule/roomClimateControl_hz_1", "/schedule/a%20b"]
        );
        assert!(crate::schema::has_endpoint("GET", "/schedule/{id}"));
    }

    #[test]
    fn schedule_is_re_read_after_room_climate_events() {
        let event = json!({"@type": "DeviceServiceData", "id": "RoomClimateControl",
            "deviceId": "roomClimateControl_hz_1", "state": {}});
        assert_eq!(
            device_source_after(&event).as_deref(),
            Some("/schedule/roomClimateControl_hz_1")
        );
        for other in [
            json!({"@type": "DeviceServiceData", "id": "TemperatureLevel", "deviceId": "x"}),
            json!({"@type": "DeviceServiceData", "id": "RoomClimateControl"}),
            json!({"@type": "message", "id": "RoomClimateControl", "deviceId": "x"}),
        ] {
            assert_eq!(device_source_after(&other), None, "{other}");
        }
    }
}
