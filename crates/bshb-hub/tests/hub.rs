//! The hub against the in-memory controller.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test helpers")]

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use bshb_ha::{HaCommand, HaValue, Method};
use bshb_hub::testing::{FakeController, Request};
use bshb_hub::{ControllerError, Documents, Hub, HubConfig, HubError, Update};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

const ROOT: &str = "00-00-00-00-00-01";
const PLUG: &str = "hdm:ZigBee:0000000000000010#2";
const SWITCH: &str = "hdm:ZigBee:0000000000000010#2_PowerSwitch_switch";
const GUESTS: &str = "00-00-00-00-00-01_userdefinedstate_u1";

fn documents() -> Documents {
    Documents::from_value(&json!({
        "information": {"version": "10.0"},
        "devices": [{"@type": "device", "id": PLUG, "rootDeviceId": ROOT, "deviceModel": "PLUG_COMPACT",
            "name": "Plug", "status": "AVAILABLE", "deviceServiceIds": ["PowerSwitch"]}],
        "services": [{"@type": "DeviceServiceData", "id": "PowerSwitch", "deviceId": PLUG,
            "state": {"@type": "powerSwitchState", "switchState": "OFF"}}],
        "rooms": [],
        "scenarios": [{"@type": "scenario", "id": "s1", "name": "Movie"}],
        "userdefinedstates": [{"@type": "userDefinedState", "id": "u1", "name": "Guests", "state": false}]
    }))
}

async fn connect(fake: &FakeController) -> Hub {
    let config = HubConfig {
        probe_interval: Duration::from_millis(50),
        ..HubConfig::default()
    };
    Hub::connect(Arc::new(fake.clone()), config).await.unwrap()
}

async fn next(rx: &mut UnboundedReceiver<Update>) -> Update {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("update in time")
        .expect("feed running")
}

fn ids(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

#[tokio::test]
async fn connect_loads_the_snapshot() {
    let fake = FakeController::new(documents());
    let hub = connect(&fake).await;
    assert_eq!(hub.controller_id(), ROOT);
    let snapshot = hub.snapshot();
    assert_eq!(snapshot.controller.sw_version.as_deref(), Some("10.0"));
    assert_eq!(snapshot.devices.len(), 1);
    // switch, scenario, user-defined state, controller firmware update and restart
    assert_eq!(snapshot.entities.len(), 5);
    assert_eq!(hub.value(SWITCH), Some(HaValue::Bool(false)));
    assert!(hub.online());
    assert!(hub.is_available(PLUG));
    assert_eq!(hub.error(), None);
}

#[tokio::test]
async fn connect_fails_when_not_paired_or_unreachable() {
    let fake = FakeController::new(documents());
    fake.set_paired(false);
    let err = Hub::connect(Arc::new(fake.clone()), HubConfig::default())
        .await
        .unwrap_err();
    assert!(matches!(err, ControllerError::NotPaired(_)), "{err:?}");
    fake.set_reachable(false);
    let err = Hub::connect(Arc::new(fake), HubConfig::default())
        .await
        .unwrap_err();
    assert!(matches!(err, ControllerError::Unreachable(_)), "{err:?}");
}

#[tokio::test]
async fn events_update_values() {
    let fake = FakeController::new(documents());
    let hub = connect(&fake).await;
    let mut rx = hub.start().unwrap();
    // the subscription refreshes everything once
    let first = next(&mut rx).await;
    assert!(first.online);
    assert!(first.refreshed, "reloaded values are not events");
    assert_eq!(first.changed.len(), 5);
    fake.push_event(
        json!({"@type": "DeviceServiceData", "id": "PowerSwitch", "deviceId": PLUG,
        "state": {"@type": "powerSwitchState", "switchState": "ON"}}),
    );
    let update = next(&mut rx).await;
    assert_eq!(update.changed, ids(&[SWITCH]));
    assert!(!update.structure_changed);
    assert!(!update.refreshed);
    assert_eq!(hub.value(SWITCH), Some(HaValue::Bool(true)));
    assert!(matches!(hub.start(), Err(HubError::Usage(_))));
    hub.close().await;
    assert_eq!(fake.subscribers(), 0);
    assert!(rx.recv().await.is_none(), "updates end after close");
}

#[tokio::test]
async fn commands_send_requests_and_their_state_comes_back() {
    let fake = FakeController::new(documents());
    let hub = connect(&fake).await;
    let mut rx = hub.start().unwrap();
    next(&mut rx).await;
    hub.command(SWITCH, &HaCommand::TurnOn).await.unwrap();
    assert_eq!(
        fake.requests(),
        [Request {
            method: Method::Put,
            path: "/smarthome/devices/hdm:ZigBee:0000000000000010%232/services/PowerSwitch/state"
                .to_owned(),
            body: Some(json!({"@type": "powerSwitchState", "switchState": "ON"})),
        }]
    );
    assert_eq!(next(&mut rx).await.changed, ids(&[SWITCH]));
    assert_eq!(hub.value(SWITCH), Some(HaValue::Bool(true)));

    hub.command(GUESTS, &HaCommand::TurnOn).await.unwrap();
    assert_eq!(next(&mut rx).await.changed, ids(&[GUESTS]));
    assert_eq!(hub.value(GUESTS), Some(HaValue::Bool(true)));

    fake.clear_requests();
    hub.command("00-00-00-00-00-01_scenario_s1", &HaCommand::Press)
        .await
        .unwrap();
    assert_eq!(fake.requests()[0].path, "/smarthome/scenarios/s1/triggers");

    let err = hub.command(SWITCH, &HaCommand::Press).await.unwrap_err();
    assert!(matches!(err, HubError::Command(_)), "{err:?}");
    let err = hub.command("nope", &HaCommand::Press).await.unwrap_err();
    assert_eq!(err, HubError::UnknownEntity("nope".to_owned()));
    fake.set_reachable(false);
    let err = hub.command(SWITCH, &HaCommand::TurnOff).await.unwrap_err();
    assert!(matches!(
        err,
        HubError::Controller(ControllerError::Unreachable(_))
    ));
    hub.close().await;
}

#[tokio::test]
async fn outages_are_reported_and_recovered_with_a_refresh() {
    let fake = FakeController::new(documents());
    let hub = connect(&fake).await;
    let mut rx = hub.start().unwrap();
    next(&mut rx).await;
    fake.set_reachable(false);
    let update = next(&mut rx).await;
    assert!(!update.online);
    assert!(matches!(
        update.error,
        Some(ControllerError::Unreachable(_))
    ));
    assert!(!hub.online());
    assert!(!hub.is_available(PLUG));
    // a change while offline is seen through the refresh when the controller is back
    fake.set_service_state(
        PLUG,
        "PowerSwitch",
        json!({"@type": "powerSwitchState", "switchState": "ON"}),
    );
    fake.set_reachable(true);
    let update = next(&mut rx).await;
    assert!(update.online);
    assert_eq!(update.error, None);
    assert!(update.changed.contains(SWITCH));
    assert_eq!(hub.value(SWITCH), Some(HaValue::Bool(true)));
    hub.close().await;
}

#[tokio::test]
async fn a_probe_notices_the_controller_is_back() {
    let fake = FakeController::new(documents());
    let hub = connect(&fake).await;
    let mut rx = hub.start().unwrap();
    next(&mut rx).await;
    // a failed poll, then the feed stays silent (an empty poll yields nothing)
    fake.push_error(ControllerError::Unreachable("timeout".to_owned()));
    assert!(!next(&mut rx).await.online);
    let update = next(&mut rx).await;
    assert!(update.online, "probed after the probe interval");
    hub.close().await;
}

#[tokio::test]
async fn revoked_pairing_is_reported() {
    let fake = FakeController::new(documents());
    let hub = connect(&fake).await;
    let mut rx = hub.start().unwrap();
    next(&mut rx).await;
    fake.set_paired(false);
    let update = next(&mut rx).await;
    assert!(matches!(update.error, Some(ControllerError::NotPaired(_))));
    hub.close().await;
}

#[tokio::test]
async fn new_devices_outdate_the_snapshot() {
    let fake = FakeController::new(documents());
    let hub = connect(&fake).await;
    let mut rx = hub.start().unwrap();
    next(&mut rx).await;
    fake.push_event(json!({"@type": "device", "id": "hdm:ZigBee:0000000000000011", "rootDeviceId": ROOT,
        "deviceModel": "PLUG_COMPACT", "name": "Plug 2", "status": "AVAILABLE", "deviceServiceIds": ["PowerSwitch"]}));
    assert!(next(&mut rx).await.structure_changed);
    // resubscribing (controller restart) refreshes without structural change
    fake.resubscribe();
    let update = next(&mut rx).await;
    assert!(!update.structure_changed);
    assert!(update.refreshed);
    assert_eq!(hub.snapshot().devices.len(), 2);
    hub.close().await;
}

#[tokio::test]
async fn update_merge_keeps_the_latest_status() {
    let mut a = Update {
        changed: ids(&["a"]),
        structure_changed: true,
        refreshed: false,
        online: false,
        error: Some(ControllerError::Unreachable("x".into())),
    };
    a.merge(Update {
        changed: ids(&["b"]),
        structure_changed: false,
        refreshed: true,
        online: true,
        error: None,
    });
    assert_eq!(a.changed, ids(&["a", "b"]));
    assert!(a.structure_changed);
    assert!(a.refreshed);
    assert!(a.online);
    assert_eq!(a.error, None);
}

#[tokio::test]
async fn pairing_waits_for_the_button() {
    let fake = FakeController::new(documents());
    fake.set_paired(false);
    fake.set_pairing("secret", 2);
    let delay = Duration::from_millis(1);
    let err = fake.pair("wrong", 3, delay).await.unwrap_err();
    assert!(matches!(err, ControllerError::NotPaired(_)));
    assert!(
        fake.pair("secret", 2, delay).await.is_err(),
        "button pressed too late"
    );
    fake.set_pairing("secret", 2);
    fake.pair("secret", 3, delay).await.unwrap();
    assert!(fake.is_paired());
    let info: Value = fake.public_information().unwrap();
    assert_eq!(info["macAddress"], ROOT);
}

const MOTION_DETECTOR: &str = "hdm:ZigBee:0000000000000020";
const MOTION: &str = "hdm:ZigBee:0000000000000020_LatestMotion_motion_detected";
/// Hold time of the motion binary sensor.
const MOTION_HOLD: Duration = Duration::from_secs(180);

/// The current wall clock in milliseconds since the epoch.
fn now_millis() -> u64 {
    let since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    u64::try_from(since_epoch.as_millis()).unwrap()
}

/// `epoch_millis` as an ISO 8601 UTC timestamp.
fn iso(epoch_millis: u64) -> String {
    let days = i64::try_from(epoch_millis / 86_400_000).unwrap();
    let millis_of_day = epoch_millis % 86_400_000;
    // civil date from days since 1970-01-01 (proleptic Gregorian calendar)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        millis_of_day / 3_600_000,
        millis_of_day / 60_000 % 60,
        millis_of_day / 1000 % 60,
        millis_of_day % 1000
    )
}

fn motion_state(at: u64) -> Value {
    json!({"@type": "latestMotionState", "latestMotionDetected": iso(at)})
}

fn motion_documents(at: u64) -> Documents {
    let mut documents = documents();
    documents.devices.push(
        json!({"@type": "device", "id": MOTION_DETECTOR, "rootDeviceId": ROOT,
        "deviceModel": "MD", "name": "Hall motion", "status": "AVAILABLE",
        "deviceServiceIds": ["LatestMotion"]}),
    );
    documents
        .services
        .push(json!({"@type": "DeviceServiceData", "id": "LatestMotion",
        "deviceId": MOTION_DETECTOR, "state": motion_state(at)}));
    documents
}

#[test]
fn iso_formats_utc_timestamps() {
    assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
    assert_eq!(iso(951_782_400_123), "2000-02-29T00:00:00.123Z");
    assert_eq!(iso(1_766_331_045_006), "2025-12-21T15:30:45.006Z");
}

#[tokio::test(start_paused = true)]
async fn motion_turns_off_after_its_hold_time() {
    let an_hour_ago = now_millis() - 3_600_000;
    let fake = FakeController::new(motion_documents(an_hour_ago));
    let hub = connect(&fake).await;
    assert_eq!(hub.value(MOTION), Some(HaValue::Bool(false)));
    let mut rx = hub.start().unwrap();
    next(&mut rx).await;

    fake.push_event(json!({"@type": "DeviceServiceData", "id": "LatestMotion",
        "deviceId": MOTION_DETECTOR, "state": motion_state(now_millis())}));
    assert!(next(&mut rx).await.changed.contains(MOTION));
    assert_eq!(hub.value(MOTION), Some(HaValue::Bool(true)));

    // ten seconds before the hold time ends
    tokio::time::advance(Duration::from_secs(170)).await;
    assert!(rx.try_recv().is_err(), "still within the hold time");
    assert_eq!(hub.value(MOTION), Some(HaValue::Bool(true)));
    let expired = tokio::time::timeout(Duration::from_secs(60), rx.recv())
        .await
        .expect("motion expires in time")
        .expect("feed running");
    assert_eq!(expired.changed, ids(&[MOTION]));
    assert!(expired.online);
    assert_eq!(hub.value(MOTION), Some(HaValue::Bool(false)));

    // a refresh with an old timestamp shows no motion and arms no timer
    fake.set_service_state(MOTION_DETECTOR, "LatestMotion", motion_state(an_hour_ago));
    fake.resubscribe();
    assert!(next(&mut rx).await.refreshed);
    assert_eq!(hub.value(MOTION), Some(HaValue::Bool(false)));
    tokio::time::advance(MOTION_HOLD + Duration::from_secs(10)).await;
    assert!(rx.try_recv().is_err(), "nothing expires");
    hub.close().await;
}
