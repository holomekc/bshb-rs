//! The engine against the hub's fake controller and a fake MQTT publisher.

mod support;

use std::collections::BTreeSet;

use bshb_ha::{Method, Platform};
use bshb_hub::testing::Request;
use bshb_mqtt::topics::{EntityPath, sanitize};
use jiff::{Timestamp, ZonedDateTime};
use serde_json::{Value, json};
use support::{
    CONTROLLER, Harness, KEYPAD, LAMP, PLUG, ROOM_CLIMATE, WINDOW, automation_rule, installation,
    keypad_state, open_windows,
};

fn state_topic(path: &EntityPath) -> String {
    format!("bshb/{}/{}", path.node, path.key)
}

fn command_topic(path: &EntityPath, sub: Option<&str>) -> String {
    match sub {
        Some(sub) => format!("bshb/{}/{}/{sub}/set", path.node, path.key),
        None => format!("bshb/{}/{}/set", path.node, path.key),
    }
}

fn window_open(open: bool) -> Value {
    json!({"@type": "DeviceServiceData", "id": "ShutterContact", "deviceId": WINDOW,
        "state": {"@type": "shutterContactState", "value": if open { "OPEN" } else { "CLOSED" }}})
}

fn paths(requests: &[Request]) -> Vec<(Method, &str)> {
    requests
        .iter()
        .map(|r| (r.method, r.path.as_str()))
        .collect()
}

#[tokio::test]
async fn startup_publishes_discovery_states_and_availability() {
    let mut h = Harness::new(installation());
    h.start().await;
    let msgs = h.publisher.take();
    assert!(
        msgs.iter().all(|m| m.retain),
        "startup publishes only retained topics"
    );
    assert_eq!(
        h.publisher.last("bshb/bridge/state").as_deref(),
        Some("online")
    );
    let plug = h.entity(PLUG, Platform::Switch);
    let path = EntityPath::of(&plug);
    let config = h
        .publisher
        .last_json(&format!(
            "homeassistant/switch/bshb/{}/config",
            sanitize(&plug.unique_id)
        ))
        .expect("switch config");
    assert_eq!(config["command_topic"], command_topic(&path, None));
    assert_eq!(
        h.publisher
            .last(&format!("bshb/{}/availability", path.node))
            .as_deref(),
        Some("offline"),
        "the plug is unavailable"
    );
    assert_eq!(
        h.publisher
            .last("bshb/hdm_ZigBee_0000000000000001/availability")
            .as_deref(),
        Some("online")
    );
    let info = h
        .publisher
        .last_json("bshb/bridge/info")
        .expect("bridge info");
    // devices with entities, without the controller
    assert_eq!(info["devices"], 24);
    assert!(info["entities"].as_u64().unwrap() > 50);
    assert_eq!(info["controller_version"], "10.0.0");
    // the bridge connectivity sensor attaches the controller device
    assert!(
        h.publisher
            .last_json("homeassistant/binary_sensor/bshb/00-00-00-00-00-01_bridge/config")
            .is_some()
    );
    let subs = h.publisher.subscriptions();
    for filter in [
        "bshb/+/+/set",
        "bshb/+/+/+/set",
        "homeassistant/status",
        "homeassistant/+/bshb/+/config",
    ] {
        assert!(subs.contains(&filter.to_owned()), "{filter}");
    }
}

#[tokio::test]
async fn resubscribing_unchanged_publishes_nothing() {
    let mut h = Harness::new(installation());
    h.start().await;
    h.publisher.take();
    h.controller.resubscribe();
    h.settle().await;
    assert_eq!(h.publisher.take(), vec![]);
}

#[tokio::test]
async fn service_events_publish_changed_states_only() {
    let mut h = Harness::new(installation());
    h.start().await;
    h.event(window_open(false)).await;
    h.publisher.take();
    h.event(window_open(true)).await;
    let msgs = h.publisher.take();
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert_eq!(
        msgs[0].topic,
        "bshb/hdm_ZigBee_0000000000000001/ShutterContact_contact"
    );
    assert_eq!(msgs[0].payload, "ON");
    assert!(msgs[0].retain);
    // the same event again changes nothing
    h.event(window_open(true)).await;
    assert_eq!(h.publisher.take(), vec![]);
    // unknown event types are ignored
    h.event(json!({"@type": "somethingNew", "id": "1"})).await;
    assert_eq!(h.publisher.take(), vec![]);
}

#[tokio::test]
async fn removed_devices_are_removed_from_home_assistant() {
    let mut h = Harness::new(installation());
    h.start().await;
    let before = h.publisher.retained();
    h.publisher.take();
    let mut device = h.device(PLUG);
    device["deleted"] = json!(true);
    h.event(device).await;
    let msgs = h.publisher.take();
    let node = "hdm_ZigBee_0000000000000005";
    let owned: Vec<&String> = before
        .keys()
        .filter(|t| t.contains(node) && !t.ends_with("bridge/info"))
        .collect();
    assert!(owned.len() > 5);
    for topic in owned {
        assert!(
            msgs.iter()
                .any(|m| &m.topic == topic && m.payload.is_empty() && m.retain),
            "{topic} not cleared"
        );
    }
    assert!(msgs.iter().any(|m| m.topic == "bshb/bridge/info"));
}

#[tokio::test]
async fn new_devices_are_added() {
    let mut documents = installation();
    let lamp = documents
        .devices
        .iter()
        .position(|d| d["id"] == LAMP)
        .map(|i| documents.devices.remove(i))
        .unwrap();
    let mut h = Harness::new(documents);
    h.start().await;
    h.publisher.take();
    h.event(lamp).await;
    let msgs = h.publisher.take();
    assert!(
        msgs.iter()
            .any(|m| m.topic.starts_with("homeassistant/light/bshb/"))
    );
    assert!(
        msgs.iter()
            .any(|m| m.topic == "bshb/hdm_HUE_1/availability" && m.payload == "online")
    );
}

#[tokio::test]
async fn device_status_changes_availability() {
    let mut h = Harness::new(installation());
    h.start().await;
    h.publisher.take();
    let mut device = h.device(PLUG);
    device["status"] = json!("AVAILABLE");
    h.event(device).await;
    let msgs = h.publisher.take();
    assert!(
        msgs.iter().any(
            |m| m.topic == "bshb/hdm_ZigBee_0000000000000005/availability" && m.payload == "online"
        ),
        "{msgs:?}"
    );
}

#[tokio::test]
async fn commands_reach_the_controller() {
    let mut h = Harness::new(installation());
    h.start().await;
    let path = EntityPath::of(&h.entity(PLUG, Platform::Switch));
    let topic = command_topic(&path, None);
    h.message(&topic, "ON").await;
    assert_eq!(
        h.controller.requests(),
        [Request {
            method: Method::Put,
            path: format!("/smarthome/devices/{PLUG}/services/PowerSwitch/state"),
            body: Some(json!({"@type": "powerSwitchState", "switchState": "ON"})),
        }]
    );
    // the controller's event updates the state
    assert_eq!(h.publisher.last(&state_topic(&path)).as_deref(), Some("ON"));
    // invalid payloads, unknown entities and read-only entities send nothing
    h.message(&topic, "toggle").await;
    h.message("bshb/nope/nope/set", "ON").await;
    let window = EntityPath::of(&h.entity(WINDOW, Platform::BinarySensor));
    h.message(&command_topic(&window, None), "ON").await;
    assert_eq!(h.controller.requests().len(), 1);
    // a failing request is logged, not fatal
    h.controller.set_paired(false);
    h.message(&topic, "OFF").await;
    assert_eq!(h.controller.requests().len(), 1);
}

#[tokio::test]
async fn light_commands_send_every_request() {
    let mut h = Harness::new(installation());
    h.start().await;
    let p = EntityPath::of(&h.entity(LAMP, Platform::Light));
    h.message(
        &command_topic(&p, None),
        r#"{"state":"ON","brightness":255,"color_temp":2700}"#,
    )
    .await;
    let services: Vec<String> = h
        .controller
        .requests()
        .iter()
        .map(|r| r.path.rsplit('/').nth(1).unwrap().to_owned())
        .collect();
    assert_eq!(
        services,
        ["BinarySwitch", "MultiLevelSwitch", "HueColorTemperature"]
    );
}

#[tokio::test]
async fn controller_entities() {
    let mut h = Harness::new(installation());
    h.start().await;
    let guests = format!("bshb/{CONTROLLER}/userdefinedstate_uds1");
    assert_eq!(h.publisher.last(&guests).as_deref(), Some("OFF"));
    let config = h
        .publisher
        .last_json(&format!(
            "homeassistant/button/bshb/{CONTROLLER}_scenario_sc1/config"
        ))
        .expect("scenario button");
    assert_eq!(config["name"], "Good night");
    assert_eq!(
        config["availability"],
        json!([{"topic": "bshb/bridge/state"}])
    );
    h.message(&format!("bshb/{CONTROLLER}/scenario_sc1/set"), "PRESS")
        .await;
    h.publisher.take();
    h.message(&format!("{guests}/set"), "ON").await;
    let requests = h.controller.requests();
    assert_eq!(
        paths(&requests),
        [
            (Method::Post, "/smarthome/scenarios/sc1/triggers"),
            (Method::Put, "/smarthome/userdefinedstates/uds1/state")
        ]
    );
    assert_eq!(requests[1].body, Some(json!(true)));
    // the controller's event comes back as the only change
    assert_eq!(
        h.publisher
            .take()
            .iter()
            .map(|m| (m.topic.as_str(), m.payload.as_str()))
            .collect::<Vec<_>>(),
        [(guests.as_str(), "ON")]
    );
    // deleting the scenario removes its button
    h.event(json!({"@type": "scenario", "id": "sc1", "deleted": true}))
        .await;
    let msgs = h.publisher.take();
    assert!(msgs.iter().any(|m| m.topic
        == format!("homeassistant/button/bshb/{CONTROLLER}_scenario_sc1/config")
        && m.payload.is_empty()));
}

#[tokio::test]
async fn update_entity() {
    let mut h = Harness::new(installation());
    h.start().await;
    let unique_id = format!("{CONTROLLER}_controller_firmware");
    let config = h
        .publisher
        .last_json(&format!("homeassistant/update/bshb/{unique_id}/config"))
        .expect("update config");
    assert_eq!(config["device_class"], "firmware");
    assert_eq!(config["payload_install"], "INSTALL");
    assert_eq!(
        config["availability"],
        json!([{"topic": "bshb/bridge/state"}])
    );
    let state = config["state_topic"].as_str().unwrap();
    assert_eq!(state, format!("bshb/{CONTROLLER}/controller_firmware"));
    assert_eq!(
        h.publisher.last_json(state),
        Some(
            json!({"installed_version": "10.0.0", "latest_version": "10.1.0",
            "in_progress": false})
        )
    );
    h.message(config["command_topic"].as_str().unwrap(), "INSTALL")
        .await;
    assert_eq!(
        paths(&h.controller.requests()),
        [(Method::Post, "/smarthome/rootdevices/startSoftwareUpdate")]
    );
}

#[tokio::test]
async fn attributes_are_published_on_their_topic() {
    let mut h = Harness::new(installation());
    h.start().await;
    let unique_id = format!("{CONTROLLER}_doors_windows_open_windows");
    let config = h
        .publisher
        .last_json(&format!("homeassistant/sensor/bshb/{unique_id}/config"))
        .expect("open windows sensor");
    let topic = config["json_attributes_topic"].as_str().unwrap().to_owned();
    assert_eq!(
        topic,
        format!("{}/attributes", config["state_topic"].as_str().unwrap())
    );
    let attributes = h.publisher.last_json(&topic).unwrap();
    assert_eq!(attributes["open"][0]["room"], "Living room");
    // entities without attributes have no attributes topic
    let plug = h.entity(PLUG, Platform::Switch);
    let plug_config = h
        .publisher
        .last_json(&format!(
            "homeassistant/switch/bshb/{}/config",
            sanitize(&plug.unique_id)
        ))
        .unwrap();
    assert!(plug_config.get("json_attributes_topic").is_none());
    // closing the window re-reads the open windows
    h.controller
        .set_system_document("/doors-windows/openwindows", Some(open_windows(false)));
    h.publisher.take();
    h.event(window_open(false)).await;
    assert_eq!(h.publisher.last_json(&topic).unwrap()["open"], json!([]));
    assert_eq!(
        h.publisher
            .last(config["state_topic"].as_str().unwrap())
            .as_deref(),
        Some("0.0")
    );
}

#[tokio::test]
async fn device_triggers_fire_with_the_keypad_event() {
    let mut h = Harness::new(installation());
    h.start().await;
    let keypad = h.entity(KEYPAD, Platform::Event);
    let event_topic = state_topic(&EntityPath::of(&keypad));
    let triggers: Vec<(String, Value)> = h
        .publisher
        .retained()
        .into_iter()
        .filter(|(t, _)| t.starts_with("homeassistant/device_automation/bshb/"))
        .map(|(t, p)| (t, serde_json::from_str(&p).unwrap()))
        .collect();
    assert_eq!(triggers.len(), 12, "every key and press of the keypad");
    let (topic, trigger) = triggers
        .iter()
        .find(|(_, c)| c["payload"] == "upper_button_press_short")
        .expect("upper button short press");
    assert_eq!(
        *topic,
        format!(
            "homeassistant/device_automation/bshb/{}_upper_button_press_short/config",
            sanitize(&keypad.unique_id)
        )
    );
    assert_eq!(trigger["automation_type"], "trigger");
    assert_eq!(trigger["type"], "button_short_press");
    assert_eq!(trigger["subtype"], "upper_button");
    assert_eq!(trigger["topic"], event_topic);
    assert_eq!(
        trigger["device"]["identifiers"],
        json!([format!("bshb_{KEYPAD}")])
    );
    // the event entity publishes what the trigger matches
    h.publisher.take();
    h.event(keypad_state("UPPER_BUTTON", "PRESS_SHORT", 2))
        .await;
    let fired = h.publisher.take();
    assert_eq!(fired.len(), 1, "{fired:?}");
    assert_eq!(fired[0].topic, event_topic);
    let payload: Value = serde_json::from_str(&fired[0].payload).unwrap();
    assert_eq!(payload["event_type"], trigger["payload"]);
    // removing the keypad removes its triggers
    let mut device = h.device(KEYPAD);
    device["deleted"] = json!(true);
    h.event(device).await;
    assert!(
        h.publisher
            .retained()
            .keys()
            .all(|t| !t.starts_with("homeassistant/device_automation/"))
    );
}

#[tokio::test]
async fn entity_list_changes_update_discovery() {
    let mut h = Harness::new(installation());
    h.start().await;
    let config = |id: &str| {
        format!(
            "homeassistant/switch/bshb/{CONTROLLER}_automation_rule_{id}_automation_rule/config"
        )
    };
    assert!(h.publisher.retained().contains_key(&config("rule-1")));
    h.event(automation_rule("rule-2", "Night", false)).await;
    assert!(h.publisher.retained().contains_key(&config("rule-2")));
    h.event(automation_rule("rule-2", "Night", true)).await;
    h.event(json!({"@type": "automationRule", "id": "rule-1", "deleted": true}))
        .await;
    let retained = h.publisher.retained();
    assert!(!retained.contains_key(&config("rule-1")));
    assert!(!retained.contains_key(&config("rule-2")));
}

#[tokio::test]
async fn temporary_temperature() {
    let mut h = Harness::new(installation());
    h.start().await;
    let climate = h.entity(ROOM_CLIMATE, Platform::Climate);
    let topic = command_topic(&EntityPath::of(&climate), Some("temporary"));
    let operation = format!(
        "/smarthome/devices/{ROOM_CLIMATE}/services/RoomClimateControl/operation/startCustomDuration"
    );

    let before = Timestamp::now();
    h.message(&topic, r#"{"temperature": 21.5, "duration": 90}"#)
        .await;
    let requests = h.controller.requests();
    assert_eq!(paths(&requests), [(Method::Post, operation.as_str())]);
    let body = requests[0].body.clone().unwrap();
    assert_eq!(body[0], 21.5);
    let until = body[1].as_str().unwrap();
    let local = ZonedDateTime::now();
    assert!(
        until.ends_with(&local.strftime("%:z").to_string()),
        "{until} is local time"
    );
    let minutes = until.parse::<Timestamp>().unwrap().duration_since(before);
    assert!(
        (89 * 60..=91 * 60).contains(&minutes.as_secs()),
        "{until} is 90 minutes ahead"
    );

    h.controller.clear_requests();
    let end = Timestamp::now()
        .checked_add(jiff::SignedDuration::from_hours(2))
        .unwrap();
    h.message(
        &topic,
        &json!({"temperature": 19, "until": end.to_string()}).to_string(),
    )
    .await;
    let requests = h.controller.requests();
    assert_eq!(requests.len(), 1);
    let until = requests[0].body.as_ref().unwrap()[1].as_str().unwrap();
    assert_eq!(
        until.parse::<Timestamp>().unwrap().as_second(),
        end.as_second()
    );

    h.controller.clear_requests();
    for invalid in [
        r#"{"temperature": 21}"#,
        r#"{"temperature": 21, "duration": 0}"#,
        r#"{"temperature": 21, "until": "tomorrow"}"#,
        "21",
    ] {
        h.message(&topic, invalid).await;
    }
    assert_eq!(h.controller.requests(), vec![]);
}

#[tokio::test]
async fn home_assistant_birth_republishes_everything() {
    let mut h = Harness::new(installation());
    h.start().await;
    let first = h.publisher.retained().len();
    h.publisher.take();
    h.message("homeassistant/status", "offline").await;
    assert_eq!(h.publisher.take(), vec![]);
    h.message("homeassistant/status", "online").await;
    assert_eq!(h.publisher.take().len(), first);
}

#[tokio::test]
async fn reconnect_republishes_and_disconnect_queues_nothing() {
    let mut h = Harness::new(installation());
    h.start().await;
    h.event(window_open(false)).await;
    let first = h.publisher.retained().len();
    h.publisher.take();
    h.engine.on_disconnected();
    h.event(window_open(true)).await;
    assert_eq!(h.publisher.take(), vec![]);
    h.engine.on_connected();
    let msgs = h.publisher.take();
    assert_eq!(msgs.len(), first);
    assert!(
        msgs.iter()
            .any(|m| m.topic.ends_with("ShutterContact_contact") && m.payload == "ON")
    );
}

#[tokio::test]
async fn publish_failures_are_retried_on_the_next_change() {
    let mut h = Harness::new(installation());
    h.publisher.fail(true);
    h.start().await;
    assert_eq!(h.publisher.retained().len(), 0);
    h.publisher.fail(false);
    h.event(window_open(false)).await;
    assert!(h.publisher.retained().len() > 100);
}

#[tokio::test]
async fn unreachable_controller_at_start() {
    let mut h = Harness::new(installation());
    h.controller.set_reachable(false);
    h.connect();
    assert!(!h.attach().await);
    assert_eq!(
        h.publisher.last("bshb/bridge/state").as_deref(),
        Some("offline")
    );
    assert_eq!(h.publisher.retained().len(), 1, "only the bridge state");
    h.controller.set_reachable(true);
    assert!(h.attach().await);
    assert_eq!(
        h.publisher.last("bshb/bridge/state").as_deref(),
        Some("online")
    );
    assert!(h.publisher.retained().len() > 100);
}

#[tokio::test]
async fn unreachable_controller_keeps_the_last_view() {
    let mut h = Harness::new(installation());
    h.start().await;
    let before = h.publisher.retained();
    h.publisher.take();
    h.controller.set_reachable(false);
    h.settle().await;
    let msgs = h.publisher.take();
    assert_eq!(
        msgs.iter()
            .map(|m| (m.topic.as_str(), m.payload.as_str()))
            .collect::<Vec<_>>(),
        [("bshb/bridge/state", "offline")],
        "only the bridge goes offline"
    );
    // Home Assistant restarts meanwhile: the last view is published again
    h.message("homeassistant/status", "online").await;
    let mut expected = before.clone();
    expected.insert("bshb/bridge/state".into(), "offline".into());
    assert_eq!(h.publisher.retained(), expected);
    assert_eq!(h.publisher.take().len(), before.len());
    h.controller.set_reachable(true);
    h.settle().await;
    assert_eq!(
        h.publisher
            .take()
            .iter()
            .map(|m| (m.topic.as_str(), m.payload.as_str()))
            .collect::<Vec<_>>(),
        [("bshb/bridge/state", "online")]
    );
}

#[tokio::test]
async fn events_are_published_on_change_only_and_not_retained() {
    let mut h = Harness::new(installation());
    h.start().await;
    let topic = state_topic(&EntityPath::of(&h.entity(KEYPAD, Platform::Event)));
    assert!(
        h.publisher.take().iter().all(|m| m.topic != topic),
        "no event at startup"
    );
    h.event(keypad_state("UPPER_BUTTON", "PRESS_SHORT", 2))
        .await;
    let msgs = h.publisher.take();
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert_eq!(msgs[0].topic, topic);
    assert!(!msgs[0].retain);
    assert_eq!(
        serde_json::from_str::<Value>(&msgs[0].payload).unwrap(),
        json!({"event_type": "upper_button_press_short"})
    );
    h.event(keypad_state("UPPER_BUTTON", "PRESS_SHORT", 2))
        .await;
    assert_eq!(h.publisher.take(), vec![]);
    // a refresh records the latest event without replaying it
    h.controller.set_service_state(
        KEYPAD,
        "Keypad",
        keypad_state("LOWER_BUTTON", "PRESS_LONG", 3)["state"].clone(),
    );
    h.controller.resubscribe();
    h.settle().await;
    assert!(h.publisher.take().iter().all(|m| m.topic != topic));
    h.message("homeassistant/status", "online").await;
    assert!(h.publisher.take().iter().all(|m| m.topic != topic));
    h.event(keypad_state("LOWER_BUTTON", "PRESS_LONG", 3)).await;
    assert!(h.publisher.take().iter().all(|m| m.topic != topic));
}

#[tokio::test]
async fn stale_discovery_configs_are_removed() {
    let mut h = Harness::new(installation());
    h.connect();
    let stale = "homeassistant/sensor/bshb/old_device_x/config";
    // retained configs arrive before the controller is read
    h.message(stale, "{}").await;
    assert_eq!(h.publisher.last(stale), None);
    assert!(h.attach().await);
    assert_eq!(h.publisher.last(stale).as_deref(), Some(""));
    // later: own configs are kept, unknown ones removed, empty ones ignored
    h.publisher.take();
    let own = h
        .publisher
        .retained()
        .into_keys()
        .find(|t| t.starts_with("homeassistant/device_automation/"))
        .unwrap();
    h.message(&own, "{}").await;
    h.message("homeassistant/sensor/bshb/other/config", "")
        .await;
    assert_eq!(h.publisher.take(), vec![]);
    h.message("homeassistant/sensor/bshb/gone/config", "{}")
        .await;
    let msgs = h.publisher.take();
    assert_eq!(msgs.len(), 1);
    assert!(msgs[0].payload.is_empty() && msgs[0].retain);
}

#[tokio::test]
async fn discovery_can_be_disabled() {
    let mut h = Harness::with_settings(installation(), |s| s.discovery = false);
    h.start().await;
    let retained = h.publisher.retained();
    assert!(retained.keys().all(|t| !t.starts_with("homeassistant/")));
    assert!(retained.len() > 50);
    assert!(
        !h.publisher
            .subscriptions()
            .contains(&"homeassistant/status".to_owned())
    );
    // the birth message is not handled
    h.publisher.take();
    h.message("homeassistant/status", "online").await;
    assert_eq!(h.publisher.take(), vec![]);
}

#[tokio::test]
async fn shutdown_publishes_offline_unsubscribes_and_closes_the_session() {
    let mut h = Harness::new(installation());
    h.start().await;
    assert_eq!(h.controller.subscribers(), 1);
    h.publisher.take();
    h.engine.shutdown().await;
    assert_eq!(
        h.publisher.last("bshb/bridge/state").as_deref(),
        Some("offline")
    );
    assert_eq!(h.publisher.unsubscriptions().len(), 4);
    assert_eq!(h.controller.subscribers(), 0);
}

#[tokio::test]
async fn retained_commands_are_ignored() {
    let mut h = Harness::new(installation());
    h.start().await;
    let path = EntityPath::of(&h.entity(PLUG, Platform::Switch));
    h.engine
        .on_message(&command_topic(&path, None), b"ON", true)
        .await;
    assert_eq!(h.controller.requests(), vec![]);
}

#[tokio::test]
async fn topics_removed_while_disconnected_are_cleared_on_reconnect() {
    let mut h = Harness::new(installation());
    h.start().await;
    h.engine.on_disconnected();
    let mut device = h.device(PLUG);
    device["deleted"] = json!(true);
    h.event(device).await;
    h.engine.on_connected();
    let left: Vec<String> = h
        .publisher
        .retained()
        .into_keys()
        .filter(|t| t.contains("hdm_ZigBee_0000000000000005"))
        .collect();
    assert_eq!(left, Vec::<String>::new());
}

#[tokio::test]
async fn devices_with_colliding_topics_are_skipped() {
    let mut documents = installation();
    // sorts after the original, which therefore keeps the topics
    let twin_id = WINDOW.replace(':', "_");
    let mut twin = support::device(&documents, WINDOW);
    twin["id"] = json!(twin_id);
    twin["name"] = json!("Twin");
    twin["status"] = json!("UNAVAILABLE");
    let services: Vec<Value> = documents
        .services
        .iter()
        .filter(|s| s["deviceId"] == WINDOW)
        .map(|s| {
            let mut s = s.clone();
            s["deviceId"] = json!(twin_id);
            s
        })
        .collect();
    documents.devices.push(twin);
    documents.services.extend(services);
    let mut h = Harness::new(documents);
    h.start().await;
    let configs = h.publisher.retained();
    let owners: BTreeSet<String> = configs
        .iter()
        .filter(|(t, _)| t.starts_with("homeassistant/"))
        .filter_map(|(_, p)| serde_json::from_str::<Value>(p).ok())
        .filter(|c| {
            c["state_topic"]
                .as_str()
                .is_some_and(|t| t.starts_with("bshb/hdm_ZigBee_0000000000000001/"))
        })
        .filter_map(|c| c["device"]["name"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(owners.len(), 1, "{owners:?}");
    assert_eq!(
        h.publisher
            .last("bshb/hdm_ZigBee_0000000000000001/availability")
            .as_deref(),
        Some("online")
    );
}
