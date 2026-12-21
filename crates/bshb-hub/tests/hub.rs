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
