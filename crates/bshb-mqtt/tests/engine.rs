//! The engine against a fake controller and a fake MQTT publisher.

mod support;

use bshb_ha::{Command, Method, Platform};
use bshb_mqtt::controller::ControllerEvent;
use bshb_mqtt::topics::EntityPath;
use serde_json::{Value, json};
use support::{
    CONTROLLER, Harness, KEYPAD, LAMP, PLUG, WINDOW, entity, installation, keypad_state,
};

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
    let plug = entity(&h.snapshot(), PLUG, Platform::Switch);
    let path = EntityPath::of(&plug);
    let config = h
        .publisher
        .last_json(&format!(
            "homeassistant/switch/bshb/{}/config",
            bshb_mqtt::topics::sanitize(&plug.unique_id)
        ))
        .expect("switch config");
    assert_eq!(
        config["command_topic"],
        format!("bshb/{}/{}/set", path.node, path.key)
    );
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
    assert_eq!(info["devices"], 26);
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
async fn unchanged_refresh_publishes_nothing() {
    let mut h = Harness::new(installation());
    h.start().await;
    h.publisher.take();
    h.engine.refresh().await;
    assert_eq!(h.publisher.take(), vec![]);
    h.engine
        .on_controller_event(ControllerEvent::Subscribed)
        .await;
    assert_eq!(h.publisher.take(), vec![]);
    assert_eq!(h.controller.snapshots(), 3);
}

#[tokio::test]
async fn service_events_publish_changed_states_only() {
    let mut h = Harness::new(installation());
    h.start().await;
    h.publisher.take();
    let event = json!({"@type": "DeviceServiceData", "id": "ShutterContact", "deviceId": WINDOW,
        "state": {"@type": "shutterContactState", "value": "OPEN"}});
    h.engine
        .on_controller_event(ControllerEvent::Event(event.clone()))
        .await;
    let msgs = h.publisher.take();
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert_eq!(
        msgs[0].topic,
        "bshb/hdm_ZigBee_0000000000000001/ShutterContact_contact"
    );
    assert_eq!(msgs[0].payload, "ON");
    assert!(msgs[0].retain);
    // the same event again changes nothing
    h.engine
        .on_controller_event(ControllerEvent::Event(event))
        .await;
    assert_eq!(h.publisher.take(), vec![]);
    // unknown event types are ignored
    h.engine
        .on_controller_event(ControllerEvent::Event(
            json!({"@type": "message", "id": "1"}),
        ))
        .await;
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
    h.engine
        .on_controller_event(ControllerEvent::Event(device))
        .await;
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
async fn new_devices_are_added_after_a_refresh() {
    let mut snapshot = installation();
    let lamp = snapshot
        .devices
        .iter()
        .position(|d| d["id"] == LAMP)
        .map(|i| snapshot.devices.remove(i))
        .unwrap();
    let mut h = Harness::new(snapshot);
    h.start().await;
    h.publisher.take();
    h.engine
        .on_controller_event(ControllerEvent::Event(lamp.clone()))
        .await;
    assert!(h.engine.needs_refresh());
    assert_eq!(h.publisher.take(), vec![]);
    h.controller.update(|s| s.devices.push(lamp));
    h.engine.refresh().await;
    assert!(!h.engine.needs_refresh());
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
    h.engine
        .on_controller_event(ControllerEvent::Event(device))
        .await;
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
    let plug = entity(&h.snapshot(), PLUG, Platform::Switch);
    let path = EntityPath::of(&plug);
    let topic = format!("bshb/{}/{}/set", path.node, path.key);
    h.engine.on_message(&topic, b"ON").await;
    assert_eq!(
        h.controller.executed(),
        vec![Command::PutState {
            device_id: PLUG.into(),
            service_id: "PowerSwitch".into(),
            patch: json!({"@type": "powerSwitchState", "switchState": "ON"}),
        }]
    );
    // invalid payloads, unknown entities and read-only entities send nothing
    h.engine.on_message(&topic, b"toggle").await;
    h.engine.on_message("bshb/nope/nope/set", b"ON").await;
    let window = entity(&h.snapshot(), WINDOW, Platform::BinarySensor);
    let p = EntityPath::of(&window);
    h.engine
        .on_message(&format!("bshb/{}/{}/set", p.node, p.key), b"ON")
        .await;
    assert_eq!(h.controller.executed().len(), 1);
    // a failing request is logged, not fatal
    h.controller.fail_commands(true);
    h.engine.on_message(&topic, b"OFF").await;
    assert_eq!(h.controller.executed().len(), 2);
}

#[tokio::test]
async fn light_commands_send_every_request() {
    let mut h = Harness::new(installation());
    h.start().await;
    let lamp = entity(&h.snapshot(), LAMP, Platform::Light);
    let p = EntityPath::of(&lamp);
    h.engine
        .on_message(
            &format!("bshb/{}/{}/set", p.node, p.key),
            br#"{"state":"ON","brightness":255,"color_temp":2700}"#,
        )
        .await;
    let services: Vec<String> = h
        .controller
        .executed()
        .iter()
        .map(|c| match c {
            Command::PutState { service_id, .. } => service_id.clone(),
            other => panic!("{other:?}"),
        })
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
    assert_eq!(
        h.publisher
            .last(&format!("bshb/{CONTROLLER}/userdefinedstate_uds1"))
            .as_deref(),
        Some("OFF")
    );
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
    h.engine
        .on_message(&format!("bshb/{CONTROLLER}/scenario_sc1/set"), b"PRESS")
        .await;
    h.engine
        .on_message(
            &format!("bshb/{CONTROLLER}/userdefinedstate_uds1/set"),
            b"ON",
        )
        .await;
    let executed = h.controller.executed();
    assert_eq!(executed[0].method(), Method::Post);
    assert_eq!(executed[0].path(), "/scenarios/sc1/triggers");
    assert_eq!(executed[1].path(), "/userdefinedstates/uds1/state");
    assert_eq!(executed[1].body(), Some(&json!(true)));
    h.publisher.take();
    h.engine
        .on_controller_event(ControllerEvent::Event(
            json!({"@type": "userDefinedState", "id": "uds1", "name": "Guests", "state": true}),
        ))
        .await;
    assert_eq!(
        h.publisher
            .take()
            .iter()
            .map(|m| (m.topic.as_str(), m.payload.as_str()))
            .collect::<Vec<_>>(),
        [(
            format!("bshb/{CONTROLLER}/userdefinedstate_uds1").as_str(),
            "ON"
        )]
    );
    // deleting the scenario removes its button
    h.engine
        .on_controller_event(ControllerEvent::Event(
            json!({"@type": "scenario", "id": "sc1", "deleted": true}),
        ))
        .await;
    let msgs = h.publisher.take();
    assert!(msgs.iter().any(|m| m.topic
        == format!("homeassistant/button/bshb/{CONTROLLER}_scenario_sc1/config")
        && m.payload.is_empty()));
}

#[tokio::test]
async fn home_assistant_birth_republishes_everything() {
    let mut h = Harness::new(installation());
    h.start().await;
    let first = h.publisher.retained().len();
    h.publisher.take();
    h.engine
        .on_message("homeassistant/status", b"offline")
        .await;
    assert_eq!(h.publisher.take(), vec![]);
    h.engine.on_message("homeassistant/status", b"online").await;
    assert_eq!(h.publisher.take().len(), first);
}

#[tokio::test]
async fn reconnect_republishes_and_disconnect_queues_nothing() {
    let mut h = Harness::new(installation());
    h.start().await;
    let first = h.publisher.retained().len();
    h.publisher.take();
    h.engine.on_disconnected();
    let event = json!({"@type": "DeviceServiceData", "id": "ShutterContact", "deviceId": WINDOW,
        "state": {"@type": "shutterContactState", "value": "OPEN"}});
    h.engine
        .on_controller_event(ControllerEvent::Event(event))
        .await;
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
    let event = json!({"@type": "DeviceServiceData", "id": "ShutterContact", "deviceId": WINDOW,
        "state": {"@type": "shutterContactState", "value": "OPEN"}});
    h.engine
        .on_controller_event(ControllerEvent::Event(event))
        .await;
    assert!(h.publisher.retained().len() > 100);
}

#[tokio::test]
async fn unreachable_controller_takes_the_bridge_offline() {
    let mut h = Harness::new(installation());
    h.controller.fail_snapshots(true);
    h.start().await;
    assert_eq!(
        h.publisher.last("bshb/bridge/state").as_deref(),
        Some("offline")
    );
    assert!(h.engine.needs_refresh());
    assert_eq!(h.publisher.retained().len(), 1, "only the bridge state");
    h.controller.fail_snapshots(false);
    h.engine.refresh().await;
    assert_eq!(
        h.publisher.last("bshb/bridge/state").as_deref(),
        Some("online")
    );
    h.engine
        .on_controller_event(ControllerEvent::Error("timeout".into()))
        .await;
    assert_eq!(
        h.publisher.last("bshb/bridge/state").as_deref(),
        Some("offline")
    );
    assert!(h.engine.needs_refresh());
    h.engine
        .on_controller_event(ControllerEvent::Subscribed)
        .await;
    assert_eq!(
        h.publisher.last("bshb/bridge/state").as_deref(),
        Some("online")
    );
}

#[tokio::test]
async fn events_are_published_on_change_only_and_not_retained() {
    let mut h = Harness::new(installation());
    h.start().await;
    let keypad = entity(&h.snapshot(), KEYPAD, Platform::Event);
    let p = EntityPath::of(&keypad);
    let topic = format!("bshb/{}/{}", p.node, p.key);
    assert!(
        h.publisher.take().iter().all(|m| m.topic != topic),
        "no event at startup"
    );
    let press = |ts: i64| ControllerEvent::Event(keypad_state("UPPER_BUTTON", "PRESS_SHORT", ts));
    h.engine.on_controller_event(press(2)).await;
    let msgs = h.publisher.take();
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert_eq!(msgs[0].topic, topic);
    assert!(!msgs[0].retain);
    assert_eq!(
        serde_json::from_str::<Value>(&msgs[0].payload).unwrap(),
        json!({"event_type": "upper_button_press_short"})
    );
    h.engine.on_controller_event(press(2)).await;
    assert_eq!(h.publisher.take(), vec![]);
    // a refresh records the latest event without replaying it
    h.controller.update(|s| {
        for service in &mut s.services {
            if service["deviceId"] == KEYPAD && service["id"] == "Keypad" {
                *service = keypad_state("LOWER_BUTTON", "PRESS_LONG", 3);
            }
        }
    });
    h.engine.refresh().await;
    assert!(h.publisher.take().iter().all(|m| m.topic != topic));
    h.engine.on_message("homeassistant/status", b"online").await;
    assert!(h.publisher.take().iter().all(|m| m.topic != topic));
}

#[tokio::test]
async fn stale_discovery_configs_are_removed() {
    let mut h = Harness::new(installation());
    h.connect();
    let stale = "homeassistant/sensor/bshb/old_device_x/config";
    // retained configs arrive before the first snapshot
    h.engine.on_message(stale, b"{}").await;
    assert_eq!(h.publisher.last(stale), None);
    h.engine.refresh().await;
    assert_eq!(h.publisher.last(stale).as_deref(), Some(""));
    // later: own configs are kept, unknown ones removed, empty ones ignored
    h.publisher.take();
    let own = h
        .publisher
        .retained()
        .into_keys()
        .find(|t| t.starts_with("homeassistant/switch/"))
        .unwrap();
    h.engine.on_message(&own, b"{}").await;
    h.engine
        .on_message("homeassistant/sensor/bshb/other/config", b"")
        .await;
    assert_eq!(h.publisher.take(), vec![]);
    h.engine
        .on_message("homeassistant/sensor/bshb/gone/config", b"{}")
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
    h.engine.on_message("homeassistant/status", b"online").await;
    assert_eq!(h.publisher.take(), vec![]);
}

#[tokio::test]
async fn shutdown_publishes_offline_and_unsubscribes() {
    let mut h = Harness::new(installation());
    h.start().await;
    h.publisher.take();
    h.engine.shutdown();
    assert_eq!(
        h.publisher.last("bshb/bridge/state").as_deref(),
        Some("offline")
    );
    assert_eq!(h.publisher.unsubscriptions().len(), 4);
}
