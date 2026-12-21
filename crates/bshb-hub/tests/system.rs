//! The system layer (controller-level features) through the hub and the in-memory controller.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test helpers")]

use std::sync::Arc;
use std::time::Duration;

use bshb_ha::{HaCommand, HaValue, IssueSeverity, Method};
use bshb_hub::testing::{FakeController, Request};
use bshb_hub::{ControllerError, Documents, Hub, HubConfig, HubError, Update};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

const ROOT: &str = "00-00-00-00-00-01";
const RCC: &str = "roomClimateControl_hz_1";
const WINDOW: &str = "hdm:ZigBee:0000000000000001";
const KEYPAD: &str = "hdm:ZigBee:0000000000000002";
const MESSAGE: &str = "00000000-0000-0000-0000-000000000001";

const MESSAGES: &str = "00-00-00-00-00-01_messages_messages";
const OPEN_WINDOWS: &str = "00-00-00-00-00-01_doors_windows_open_windows";
const RULE: &str = "00-00-00-00-00-01_automation_rule_rule-1_automation_rule";
const RULE_2: &str = "00-00-00-00-00-01_automation_rule_rule-2_automation_rule";
const SCHEDULE: &str = "roomClimateControl_hz_1_RoomClimateControl_schedule";
const DROP: &str = "roomClimateControl_hz_1_temperature_drop_hz_1_temperature_drop";

fn window(open: bool) -> Value {
    let item = json!({"identifier": WINDOW, "name": "Window", "roomName": "Living room"});
    let open = if open { vec![item.clone()] } else { Vec::new() };
    json!({"allWindows": [item], "openWindows": open, "allDoors": [], "openDoors": [],
        "allOthers": [], "openOthers": []})
}

fn base() -> Value {
    json!({
        "information": {"version": "10.0"},
        "devices": [
            {"@type": "device", "id": RCC, "rootDeviceId": ROOT, "name": "-RoomClimateControl-",
                "roomId": "hz_1", "deviceModel": "ROOM_CLIMATE_CONTROL", "status": "AVAILABLE",
                "deviceServiceIds": ["RoomClimateControl"]},
            {"@type": "device", "id": WINDOW, "rootDeviceId": ROOT, "name": "Window",
                "roomId": "hz_1", "deviceModel": "SWD2", "status": "AVAILABLE",
                "deviceServiceIds": ["ShutterContact"]},
            {"@type": "device", "id": KEYPAD, "rootDeviceId": ROOT, "name": "Switch",
                "roomId": "hz_1", "deviceModel": "SWITCH2", "status": "AVAILABLE",
                "deviceServiceIds": ["Keypad"]}
        ],
        "services": [
            {"@type": "DeviceServiceData", "id": "RoomClimateControl", "deviceId": RCC,
                "state": {"@type": "climateControlState", "away": false,
                    "activeScheduleId": "schedule-2", "setpointTemperature": 21.0}},
            {"@type": "DeviceServiceData", "id": "ShutterContact", "deviceId": WINDOW,
                "state": {"@type": "shutterContactState", "value": "OPEN"}}
        ],
        "rooms": [{"@type": "room", "id": "hz_1", "name": "Living room"}],
        "scenarios": [],
        "userdefinedstates": []
    })
}

fn with_system() -> Documents {
    let mut value = base();
    value["system"] = json!({
        "/doors-windows/openwindows": window(true),
        "/messages": [{"@type": "message", "id": MESSAGE,
            "messageCode": {"name": "DEVICE_UNAVAILABLE", "category": "WARNING"},
            "sourceType": "DEVICE", "sourceId": WINDOW, "timestamp": 1, "flags": [],
            "arguments": {}}],
        "/schedule/meta": {RCC: [
            {"id": "schedule-1", "attributeExtensionMap": {"ScheduleType": "SYSTEM"}},
            {"id": "schedule-2", "name": "Weekdays", "attributeExtensionMap": {"ScheduleType": "CUSTOM"}}
        ]},
        "/automation/rules": [
            {"@type": "automationRule", "id": "rule-1", "name": "Evening", "enabled": true, "deleted": false}
        ],
        "/climate/temperaturedropservice": [
            {"@type": "roomTemperatureDropService", "roomId": "hz_1", "configuration": {"enabled": true}}
        ]
    });
    Documents::from_value(&value)
}

fn config(refresh: Duration) -> HubConfig {
    HubConfig {
        probe_interval: Duration::from_millis(50),
        system_refresh_interval: refresh,
    }
}

async fn connect(fake: &FakeController, refresh: Duration) -> Hub {
    Hub::connect(Arc::new(fake.clone()), config(refresh))
        .await
        .unwrap()
}

async fn next(rx: &mut UnboundedReceiver<Update>) -> Update {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("update in time")
        .expect("feed running")
}

/// Starts the hub and consumes the initial refresh.
async fn started(hub: &Hub) -> UnboundedReceiver<Update> {
    let mut rx = hub.start().unwrap();
    assert!(next(&mut rx).await.refreshed);
    rx
}

fn has(hub: &Hub, unique_id: &str) -> bool {
    hub.snapshot()
        .entities
        .iter()
        .any(|e| e.unique_id == unique_id)
}

const HOUR: Duration = Duration::from_secs(3600);

#[tokio::test]
async fn absent_sources_yield_no_entities() {
    // every system source but `/information` answers 404
    let fake = FakeController::new(Documents::from_value(&base()));
    let hub = connect(&fake, HOUR).await;
    let system: Vec<String> = hub
        .snapshot()
        .entities
        .into_iter()
        .filter(|e| e.service_id.starts_with("system:"))
        .map(|e| e.unique_id)
        .collect();
    assert_eq!(
        system,
        [
            "00-00-00-00-00-01_controller_firmware",
            "00-00-00-00-00-01_controller_restart"
        ]
    );
    assert!(!has(&hub, SCHEDULE));
    assert!(hub.repair_issues().is_empty());

    let fake = FakeController::new(with_system());
    let hub = connect(&fake, HOUR).await;
    for id in [MESSAGES, OPEN_WINDOWS, RULE, SCHEDULE, DROP] {
        assert!(has(&hub, id), "missing {id}");
    }
}

#[tokio::test]
async fn values_attributes_issues_and_triggers() {
    let fake = FakeController::new(with_system());
    let hub = connect(&fake, HOUR).await;
    assert_eq!(hub.value(OPEN_WINDOWS), Some(HaValue::Number(1.0)));
    // a room entity that reads a system document
    assert_eq!(hub.value(SCHEDULE), Some(HaValue::Text("Weekdays".into())));
    assert_eq!(hub.value(DROP), Some(HaValue::Bool(true)));
    let attributes = hub.attributes(OPEN_WINDOWS).unwrap();
    assert_eq!(attributes["open"][0]["room"], json!("Living room"));
    assert_eq!(hub.attributes(RULE), Some(serde_json::Map::new()));
    assert_eq!(hub.attributes("nope"), None);

    let issues = hub.repair_issues();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].severity, IssueSeverity::Warning);
    assert_eq!(issues[0].translation_placeholders["device"], "Window");
    hub.fix_issue(MESSAGE).await.unwrap();
    assert_eq!(
        fake.requests(),
        [Request {
            method: Method::Delete,
            path: format!("/smarthome/messages/{MESSAGE}"),
            body: None,
        }]
    );
    // fixed: gone at once, even if the controller sends no deleted event
    assert!(hub.repair_issues().is_empty());
    assert_eq!(hub.value(MESSAGES), Some(HaValue::Number(0.0)));
    let err = hub.fix_issue("nope").await.unwrap_err();
    assert_eq!(err, HubError::UnknownIssue("nope".to_owned()));

    let triggers = hub.device_triggers(KEYPAD);
    assert_eq!(triggers.len(), 12);
    assert!(triggers.iter().all(|(id, _)| id.starts_with(KEYPAD)));
    assert!(hub.device_triggers(WINDOW).is_empty());
}

#[tokio::test]
async fn events_update_system_values_and_entity_lists() {
    let fake = FakeController::new(with_system());
    let hub = connect(&fake, HOUR).await;
    let mut rx = started(&hub).await;
    assert_eq!(hub.value(MESSAGES), Some(HaValue::Number(1.0)));

    fake.push_event(json!({"@type": "message", "id": MESSAGE, "deleted": true}));
    let update = next(&mut rx).await;
    assert!(update.changed.contains(MESSAGES), "{update:?}");
    assert!(!update.changed.contains(RULE), "only affected entities");
    assert_eq!(hub.value(MESSAGES), Some(HaValue::Number(0.0)));
    assert!(hub.repair_issues().is_empty());

    fake.push_event(
        json!({"@type": "automationRule", "id": "rule-1", "name": "Evening",
        "enabled": false, "deleted": false}),
    );
    let update = next(&mut rx).await;
    assert_eq!(update.changed.iter().collect::<Vec<_>>(), [RULE]);
    assert!(!update.structure_changed);
    assert_eq!(hub.value(RULE), Some(HaValue::Bool(false)));

    // a new rule adds an entity
    fake.push_event(
        json!({"@type": "automationRule", "id": "rule-2", "name": "Night",
        "enabled": true, "deleted": false}),
    );
    let update = next(&mut rx).await;
    assert!(update.structure_changed);
    assert!(has(&hub, RULE_2));
    fake.push_event(json!({"@type": "automationRule", "id": "rule-2", "deleted": true}));
    assert!(next(&mut rx).await.structure_changed);
    assert!(!has(&hub, RULE_2));
    hub.close().await;
}

#[tokio::test]
async fn full_resource_puts_use_the_current_document() {
    let fake = FakeController::new(with_system());
    let hub = connect(&fake, HOUR).await;
    let mut rx = started(&hub).await;
    fake.push_event(
        json!({"@type": "roomTemperatureDropService", "roomId": "hz_1",
        "configuration": {"enabled": true, "temperatureDrop": 2.0}}),
    );
    assert!(next(&mut rx).await.changed.contains(DROP));

    hub.command(DROP, &HaCommand::TurnOff).await.unwrap();
    assert_eq!(
        fake.requests(),
        [Request {
            method: Method::Put,
            path: "/smarthome/climate/temperaturedropservice/hz_1".to_owned(),
            body: Some(
                json!({"@type": "roomTemperatureDropService", "roomId": "hz_1",
                "configuration": {"enabled": false, "temperatureDrop": 2.0}})
            ),
        }]
    );
    // the controller pushes the new document back
    assert!(next(&mut rx).await.changed.contains(DROP));
    assert_eq!(hub.value(DROP), Some(HaValue::Bool(false)));

    fake.clear_requests();
    hub.command(SCHEDULE, &HaCommand::SelectOption("system_schedule".into()))
        .await
        .unwrap();
    let request = &fake.requests()[0];
    assert_eq!(
        request.path,
        format!("/smarthome/devices/{RCC}/services/RoomClimateControl/state")
    );
    assert_eq!(
        request.body.as_ref().map(|b| &b["activeScheduleId"]),
        Some(&json!("schedule-1"))
    );
    hub.close().await;
}

#[tokio::test]
async fn non_live_sources_are_refreshed_periodically() {
    let fake = FakeController::new(with_system());
    let hub = connect(&fake, Duration::from_millis(100)).await;
    let mut rx = started(&hub).await;
    // changed on the controller without events
    fake.set_system_document("/doors-windows/openwindows", Some(window(false)));
    fake.set_system_document("/messages", Some(json!([])));
    let update = next(&mut rx).await;
    assert!(update.changed.contains(OPEN_WINDOWS), "{update:?}");
    assert!(!update.refreshed);
    assert_eq!(hub.value(OPEN_WINDOWS), Some(HaValue::Number(0.0)));
    // live sources are kept current by events only
    assert_eq!(hub.value(MESSAGES), Some(HaValue::Number(1.0)));

    // a source that disappears removes its entities
    fake.set_system_document("/schedule/meta", None);
    let update = next(&mut rx).await;
    assert!(update.structure_changed);
    assert!(!has(&hub, SCHEDULE));
    hub.close().await;
}

#[tokio::test]
async fn contact_events_re_read_open_windows() {
    let fake = FakeController::new(with_system());
    let hub = connect(&fake, HOUR).await;
    let mut rx = started(&hub).await;
    fake.set_system_document("/doors-windows/openwindows", Some(window(false)));
    fake.push_event(json!({"@type": "DeviceServiceData", "id": "ShutterContact",
        "deviceId": WINDOW, "state": {"@type": "shutterContactState", "value": "CLOSED"}}));
    let mut update = next(&mut rx).await;
    while !update.changed.contains(OPEN_WINDOWS) {
        update.merge(next(&mut rx).await);
    }
    assert_eq!(hub.value(OPEN_WINDOWS), Some(HaValue::Number(0.0)));
    hub.close().await;
}

fn http(status: u16) -> ControllerError {
    ControllerError::Http { status, code: None }
}

#[tokio::test]
async fn transient_failures_keep_the_last_document() {
    let fake = FakeController::new(with_system());
    let hub = connect(&fake, HOUR).await;
    let mut rx = started(&hub).await;
    fake.fail_get("/schedule/meta", Some(http(502)));
    fake.fail_get(
        "/automation/rules",
        Some(ControllerError::Unreachable("reset".to_owned())),
    );
    fake.resubscribe();
    let update = next(&mut rx).await;
    assert!(update.refreshed);
    assert!(!update.structure_changed, "{update:?}");
    assert!(has(&hub, SCHEDULE));
    assert!(has(&hub, RULE));
    assert_eq!(hub.value(SCHEDULE), Some(HaValue::Text("Weekdays".into())));
    hub.close().await;
}

#[tokio::test]
async fn a_failing_source_does_not_fail_the_connection() {
    let fake = FakeController::new(with_system());
    fake.fail_get(
        "/messages",
        Some(ControllerError::Unreachable("timeout".to_owned())),
    );
    fake.fail_get("/automation/rules", Some(http(500)));
    // a 403 arrives as `NotPaired`: the feature is not offered
    fake.fail_get(
        "/schedule/meta",
        Some(ControllerError::NotPaired("forbidden".to_owned())),
    );
    let hub = connect(&fake, HOUR).await;
    assert!(!has(&hub, SCHEDULE));
    assert!(!has(&hub, MESSAGES));
    assert!(!has(&hub, RULE));
    assert!(has(&hub, OPEN_WINDOWS));
}

#[tokio::test]
async fn a_rejected_periodic_refresh_keeps_the_document() {
    let fake = FakeController::new(with_system());
    let hub = connect(&fake, Duration::from_millis(50)).await;
    let mut rx = started(&hub).await;
    fake.fail_get(
        "/doors-windows/openwindows",
        Some(ControllerError::NotPaired("revoked".to_owned())),
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rx.try_recv().is_err(), "nothing changed");
    assert!(has(&hub, OPEN_WINDOWS));
    hub.close().await;
}

#[tokio::test]
async fn a_zero_refresh_interval_does_not_stop_the_hub() {
    let fake = FakeController::new(with_system());
    let hub = connect(&fake, Duration::ZERO).await;
    let mut rx = started(&hub).await;
    fake.push_event(json!({"@type": "message", "id": MESSAGE, "deleted": true}));
    let mut update = next(&mut rx).await;
    while !update.changed.contains(MESSAGES) {
        update.merge(next(&mut rx).await);
    }
    hub.close().await;
}

#[tokio::test]
async fn a_controller_without_user_defined_states_connects() {
    let fake = FakeController::new(with_system());
    fake.fail_get("/userdefinedstates", Some(http(404)));
    let hub = connect(&fake, HOUR).await;
    assert!(has(&hub, OPEN_WINDOWS));
}

#[tokio::test]
async fn commands_re_read_the_non_live_sources_they_write() {
    let fake = FakeController::new(with_system());
    // the controller applies the command but sends no event for it
    fake.set_apply_commands(false);
    let hub = connect(&fake, HOUR).await;
    let mut rx = started(&hub).await;
    assert_eq!(hub.value(DROP), Some(HaValue::Bool(true)));

    fake.set_system_document(
        "/climate/temperaturedropservice",
        Some(
            json!([{"@type": "roomTemperatureDropService", "roomId": "hz_1",
            "configuration": {"enabled": false}}]),
        ),
    );
    hub.command(DROP, &HaCommand::TurnOff).await.unwrap();
    // long before the periodic refresh (an hour)
    let update = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .expect("re-read after the command")
        .expect("feed running");
    assert!(update.changed.contains(DROP), "{update:?}");
    assert!(!update.refreshed);
    assert_eq!(hub.value(DROP), Some(HaValue::Bool(false)));
    hub.close().await;
}
