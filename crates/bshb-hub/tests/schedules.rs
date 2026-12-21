//! Per-device schedules (`/schedule/<device id>`) and the clock through the hub.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test helpers")]

use std::sync::Arc;
use std::time::Duration;

use bshb_ha::HaValue;
use bshb_hub::testing::FakeController;
use bshb_hub::{Documents, Hub, HubConfig, Update};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

const ROOT: &str = "00-00-00-00-00-01";
const RCC: &str = "roomClimateControl_hz_1";
const RCC_2: &str = "roomClimateControl_hz_2";
const NEXT_CHANGE: &str = "roomClimateControl_hz_1_RoomClimateControl_next_change";
const NEXT_CHANGE_2: &str = "roomClimateControl_hz_2_RoomClimateControl_next_change";

const DAYS: [&str; 7] = [
    "MONDAY",
    "TUESDAY",
    "WEDNESDAY",
    "THURSDAY",
    "FRIDAY",
    "SATURDAY",
    "SUNDAY",
];

/// A schedule switching every `every_minutes` minutes, every day (no time zone: UTC).
fn schedule(every_minutes: u32) -> Value {
    let profiles: Vec<Value> = DAYS
        .iter()
        .map(|day| {
            let points: Vec<Value> = (0..24 * 60)
                .step_by(every_minutes as usize)
                .map(|minute| {
                    json!({"startTimeMinutes": minute, "value": {
                        "@type": "temperatureSwitchPointValue", "temperature": 21.0}})
                })
                .collect();
            json!({"day": day, "switchPoints": points})
        })
        .collect();
    json!({"@type": "schedule", "id": "schedule-1", "profiles": profiles})
}

/// No switch points: the next change is unknown.
fn empty_schedule() -> Value {
    json!({"@type": "schedule", "id": "schedule-1", "profiles": []})
}

fn rcc(id: &str, room: &str) -> Value {
    json!({"@type": "device", "id": id, "rootDeviceId": ROOT, "name": "-RoomClimateControl-",
        "roomId": room, "deviceModel": "ROOM_CLIMATE_CONTROL", "status": "AVAILABLE",
        "deviceServiceIds": ["RoomClimateControl"]})
}

/// The room climate state without a next change from the controller.
fn climate(id: &str, setpoint: f64) -> Value {
    json!({"@type": "DeviceServiceData", "id": "RoomClimateControl", "deviceId": id,
        "state": {"@type": "climateControlState", "away": false,
            "activeScheduleId": "schedule-1", "setpointTemperature": setpoint}})
}

fn documents() -> Documents {
    Documents::from_value(&json!({
        "information": {"version": "10.0"},
        "devices": [rcc(RCC, "hz_1")],
        "services": [climate(RCC, 21.0)],
        "rooms": [
            {"@type": "room", "id": "hz_1", "name": "Living room"},
            {"@type": "room", "id": "hz_2", "name": "Bedroom"}
        ],
        "scenarios": [],
        "userdefinedstates": [],
        "system": {format!("/schedule/{RCC}"): schedule(60)}
    }))
}

async fn connect(fake: &FakeController, refresh: Duration) -> Hub {
    let config = HubConfig {
        probe_interval: Duration::from_millis(50),
        system_refresh_interval: refresh,
    };
    Hub::connect(Arc::new(fake.clone()), config).await.unwrap()
}

/// The next update within `within` (Tokio time).
async fn next(rx: &mut UnboundedReceiver<Update>, within: Duration) -> Update {
    tokio::time::timeout(within, rx.recv())
        .await
        .expect("update in time")
        .expect("feed running")
}

/// Merges updates until one changes `unique_id`.
async fn until_changed(
    rx: &mut UnboundedReceiver<Update>,
    unique_id: &str,
    within: Duration,
) -> Update {
    let mut update = next(rx, within).await;
    while !update.changed.contains(unique_id) {
        update.merge(next(rx, within).await);
    }
    update
}

async fn started(hub: &Hub) -> UnboundedReceiver<Update> {
    let mut rx = hub.start().unwrap();
    assert!(next(&mut rx, Duration::from_secs(5)).await.refreshed);
    rx
}

/// Whether the entity shows a point in time (not unknown).
fn shows_time(hub: &Hub, unique_id: &str) -> bool {
    matches!(hub.value(unique_id), Some(HaValue::Text(_)))
}

const HOUR: Duration = Duration::from_secs(3600);
const SECOND: Duration = Duration::from_secs(1);

#[tokio::test]
async fn schedules_are_read_at_start_and_after_a_resubscribe() {
    let fake = FakeController::new(documents());
    let hub = connect(&fake, HOUR).await;
    assert!(
        shows_time(&hub, NEXT_CHANGE),
        "{:?}",
        hub.value(NEXT_CHANGE)
    );

    let mut rx = started(&hub).await;
    fake.set_system_document(&format!("/schedule/{RCC}"), Some(empty_schedule()));
    fake.resubscribe();
    assert!(next(&mut rx, Duration::from_secs(5)).await.refreshed);
    assert_eq!(hub.value(NEXT_CHANGE), Some(HaValue::Unknown));
    hub.close().await;
}

#[tokio::test]
async fn a_climate_event_re_reads_the_schedule_of_its_device() {
    let fake = FakeController::new(documents());
    let hub = connect(&fake, HOUR).await;
    let mut rx = started(&hub).await;
    assert!(
        shows_time(&hub, NEXT_CHANGE),
        "{:?}",
        hub.value(NEXT_CHANGE)
    );
    // changed on the controller; only the device's event tells
    fake.set_system_document(&format!("/schedule/{RCC}"), Some(empty_schedule()));
    fake.push_event(climate(RCC, 22.0));
    until_changed(&mut rx, NEXT_CHANGE, Duration::from_secs(5)).await;
    assert_eq!(hub.value(NEXT_CHANGE), Some(HaValue::Unknown));
    hub.close().await;
}

#[tokio::test]
async fn schedules_are_re_read_periodically_also_of_new_devices() {
    let fake = FakeController::new(documents());
    let hub = connect(&fake, Duration::from_millis(100)).await;
    let mut rx = started(&hub).await;
    assert!(
        shows_time(&hub, NEXT_CHANGE),
        "{:?}",
        hub.value(NEXT_CHANGE)
    );
    fake.set_system_document(&format!("/schedule/{RCC}"), Some(empty_schedule()));
    until_changed(&mut rx, NEXT_CHANGE, Duration::from_secs(5)).await;
    assert_eq!(hub.value(NEXT_CHANGE), Some(HaValue::Unknown));

    // a room climate control added at runtime gets its schedule read, too
    fake.set_system_document(&format!("/schedule/{RCC_2}"), Some(schedule(60)));
    fake.push_event(rcc(RCC_2, "hz_2"));
    assert!(
        next(&mut rx, Duration::from_secs(5))
            .await
            .structure_changed
    );
    fake.push_event(climate(RCC_2, 20.0));
    let mut waited = Duration::ZERO;
    while !shows_time(&hub, NEXT_CHANGE_2) {
        assert!(
            waited < Duration::from_secs(5),
            "{:?}",
            hub.value(NEXT_CHANGE_2)
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
        waited += Duration::from_millis(50);
    }
    hub.close().await;
}

#[tokio::test(start_paused = true)]
async fn time_passing_alone_updates_the_next_change() {
    let fake = FakeController::new(documents());
    // no periodic refresh in time: the switch point itself re-evaluates the value
    let hub = connect(&fake, 10 * HOUR).await;
    let mut rx = started(&hub).await;
    assert!(
        shows_time(&hub, NEXT_CHANGE),
        "{:?}",
        hub.value(NEXT_CHANGE)
    );
    let before = hub.value(NEXT_CHANGE);

    // the next hourly switch point passes within the hour
    let update = until_changed(&mut rx, NEXT_CHANGE, HOUR + SECOND).await;
    assert!(!update.refreshed, "{update:?}");
    assert!(
        shows_time(&hub, NEXT_CHANGE),
        "{:?}",
        hub.value(NEXT_CHANGE)
    );
    assert_ne!(hub.value(NEXT_CHANGE), before);
    hub.close().await;
}
