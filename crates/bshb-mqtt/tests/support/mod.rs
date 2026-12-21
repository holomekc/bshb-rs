//! Fakes and fixtures shared by the integration tests.

#![allow(dead_code, reason = "not every test uses every helper")]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support: failing loudly is the point"
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bshb_ha::{EntityDescription, Language, Platform};
use bshb_hub::testing::FakeController;
use bshb_hub::{Documents, HubConfig, Update};
use bshb_mqtt::engine::{Engine, Settings};
use bshb_mqtt::mqtt::{PublishError, Publisher};
use bshb_mqtt::topics::Topics;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

pub(crate) const CONTROLLER: &str = "00-00-00-00-00-01";
pub(crate) const WINDOW: &str = "hdm:ZigBee:0000000000000001";
pub(crate) const PLUG: &str = "hdm:ZigBee:0000000000000005";
pub(crate) const LAMP: &str = "hdm:HUE:1";
pub(crate) const SHUTTER: &str = "hdm:ZigBee:00000000000000f1";
pub(crate) const KEYPAD: &str = "hdm:ZigBee:00000000000000f2";
pub(crate) const ROOM_CLIMATE: &str = "roomClimateControl_hz_1";
pub(crate) const MESSAGE: &str = "00000000-0000-0000-0000-000000000001";

/// The sanitized installation of `bshb-ha` plus a light, a shutter, a keypad, a scenario,
/// a user-defined state, a pending controller update and system documents (open windows,
/// one message, one automation rule).
pub(crate) fn installation() -> Documents {
    let mut value: Value = serde_json::from_str(include_str!(
        "../../../bshb-ha/tests/fixtures/installation.json"
    ))
    .unwrap();
    let device = |id: &str, model: &str, name: &str, ids: &[&str]| {
        json!({"@type": "device", "rootDeviceId": CONTROLLER, "id": id, "deviceModel": model,
               "manufacturer": "BOSCH", "roomId": "hz_1", "name": name, "status": "AVAILABLE",
               "profile": "GENERIC", "deviceServiceIds": ids})
    };
    let service = |device: &str, id: &str, state: Value| json!({"@type": "DeviceServiceData", "id": id, "deviceId": device, "state": state});
    let devices = value["devices"].as_array_mut().unwrap();
    devices.push(device(
        LAMP,
        "HUE_LIGHT",
        "Lamp",
        &[
            "BinarySwitch",
            "MultiLevelSwitch",
            "HueColorTemperature",
            "HSBColorActuator",
        ],
    ));
    devices.push(device(
        SHUTTER,
        "MICROMODULE_SHUTTER",
        "Shutter",
        &["ShutterControl"],
    ));
    devices.push(device(KEYPAD, "SWITCH2", "Switch", &["Keypad"]));
    value["services"].as_array_mut().unwrap().extend([
        service(
            LAMP,
            "BinarySwitch",
            json!({"@type": "binarySwitchState", "on": true}),
        ),
        service(
            LAMP,
            "MultiLevelSwitch",
            json!({"@type": "multiLevelSwitchState", "level": 50}),
        ),
        service(
            LAMP,
            "HueColorTemperature",
            json!({"@type": "colorTemperatureState", "colorTemperature": 370,
                   "colorTemperatureRange": {"minCt": 153, "maxCt": 500}}),
        ),
        service(
            LAMP,
            "HSBColorActuator",
            json!({"@type": "colorState", "rgb": 16_711_680}),
        ),
        service(
            SHUTTER,
            "ShutterControl",
            json!({"@type": "shutterControlState", "level": 0.5, "operationState": "STOPPED"}),
        ),
        keypad_state("UPPER_BUTTON", "PRESS_SHORT", 1),
    ]);
    value["scenarios"] = json!([{"@type": "scenario", "id": "sc1", "name": "Good night"}]);
    value["userdefinedstates"] =
        json!([{"@type": "userDefinedState", "id": "uds1", "name": "Guests", "state": false}]);
    value["information"] = json!({"version": "10.0.0", "updateState": "UPDATE_AVAILABLE",
        "availableSoftwareVersion": "10.1.0"});
    value["system"] = json!({
        "/doors-windows/openwindows": open_windows(true),
        "/messages": [{"@type": "message", "id": MESSAGE,
            "messageCode": {"name": "DEVICE_UNAVAILABLE", "category": "WARNING"},
            "sourceType": "DEVICE", "sourceId": PLUG, "timestamp": 1, "flags": [],
            "arguments": {}}],
        "/automation/rules": [automation_rule("rule-1", "Evening", false)],
    });
    Documents::from_value(&value)
}

/// `/doors-windows/openwindows` with the window of [`WINDOW`] open or closed.
pub(crate) fn open_windows(open: bool) -> Value {
    let item = json!({"identifier": WINDOW, "name": "Window", "roomName": "Living room"});
    let open = if open { vec![item.clone()] } else { Vec::new() };
    json!({"allWindows": [item], "openWindows": open, "allDoors": [], "openDoors": [],
        "allOthers": [], "openOthers": []})
}

pub(crate) fn automation_rule(id: &str, name: &str, deleted: bool) -> Value {
    json!({"@type": "automationRule", "id": id, "name": name, "enabled": true,
        "deleted": deleted})
}

pub(crate) fn keypad_state(key: &str, press: &str, timestamp: i64) -> Value {
    json!({"@type": "DeviceServiceData", "id": "Keypad", "deviceId": KEYPAD,
           "state": {"@type": "keypadState", "keyName": key, "eventType": press,
                     "eventTimestamp": timestamp}})
}

pub(crate) fn device(documents: &Documents, id: &str) -> Value {
    documents
        .devices
        .iter()
        .find(|d| d["id"] == id)
        .cloned()
        .unwrap()
}

/// The first entity of `platform` of a device.
pub(crate) fn entity(
    documents: &Documents,
    device_id: &str,
    platform: Platform,
) -> EntityDescription {
    bshb_ha::entities(&device(documents, device_id), &documents.services)
        .into_iter()
        .find(|e| e.platform == platform)
        .unwrap()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Msg {
    pub(crate) topic: String,
    pub(crate) payload: String,
    pub(crate) retain: bool,
}

#[derive(Debug, Default)]
struct PublisherState {
    log: Vec<Msg>,
    all: Vec<Msg>,
    subscriptions: Vec<String>,
    unsubscriptions: Vec<String>,
    fail: bool,
}

/// Records everything; clones share the record.
#[derive(Debug, Clone, Default)]
pub(crate) struct FakePublisher(Arc<Mutex<PublisherState>>);

impl FakePublisher {
    /// Messages since the last call.
    pub(crate) fn take(&self) -> Vec<Msg> {
        std::mem::take(&mut self.0.lock().unwrap().log)
    }
    /// Last payload published to `topic` (ever).
    pub(crate) fn last(&self, topic: &str) -> Option<String> {
        let state = self.0.lock().unwrap();
        state
            .all
            .iter()
            .rev()
            .find(|m| m.topic == topic)
            .map(|m| m.payload.clone())
    }
    pub(crate) fn last_json(&self, topic: &str) -> Option<Value> {
        self.last(topic).and_then(|p| serde_json::from_str(&p).ok())
    }
    /// The retained topics as a broker would keep them.
    pub(crate) fn retained(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for m in self.0.lock().unwrap().all.iter().filter(|m| m.retain) {
            if m.payload.is_empty() {
                out.remove(&m.topic);
            } else {
                out.insert(m.topic.clone(), m.payload.clone());
            }
        }
        out
    }
    pub(crate) fn subscriptions(&self) -> Vec<String> {
        self.0.lock().unwrap().subscriptions.clone()
    }
    pub(crate) fn unsubscriptions(&self) -> Vec<String> {
        self.0.lock().unwrap().unsubscriptions.clone()
    }
    pub(crate) fn fail(&self, fail: bool) {
        self.0.lock().unwrap().fail = fail;
    }
}

impl Publisher for FakePublisher {
    fn publish(&self, topic: &str, payload: &str, retain: bool) -> Result<(), PublishError> {
        let mut state = self.0.lock().unwrap();
        if state.fail {
            return Err(PublishError("queue full".into()));
        }
        let msg = Msg {
            topic: topic.to_owned(),
            payload: payload.to_owned(),
            retain,
        };
        state.log.push(msg.clone());
        state.all.push(msg);
        Ok(())
    }
    fn subscribe(&self, filter: &str) -> Result<(), PublishError> {
        self.0.lock().unwrap().subscriptions.push(filter.to_owned());
        Ok(())
    }
    fn unsubscribe(&self, filter: &str) -> Result<(), PublishError> {
        self.0
            .lock()
            .unwrap()
            .unsubscriptions
            .push(filter.to_owned());
        Ok(())
    }
}

pub(crate) fn settings() -> Settings {
    Settings {
        topics: Topics::new("bshb", "homeassistant"),
        discovery: true,
        bridge_info: true,
        language: Language::En,
        version: "0.0.0-test".into(),
        hub: HubConfig {
            probe_interval: Duration::from_secs(3600),
            system_refresh_interval: Duration::from_secs(3600),
        },
    }
}

pub(crate) struct Harness {
    pub(crate) engine: Engine<FakePublisher>,
    pub(crate) controller: FakeController,
    pub(crate) publisher: FakePublisher,
    pub(crate) documents: Documents,
    updates: Option<UnboundedReceiver<Update>>,
}

impl Harness {
    pub(crate) fn new(documents: Documents) -> Self {
        Self::with_settings(documents, |_| {})
    }

    pub(crate) fn with_settings(documents: Documents, f: impl FnOnce(&mut Settings)) -> Self {
        let controller = FakeController::new(documents.clone());
        let publisher = FakePublisher::default();
        let mut settings = settings();
        f(&mut settings);
        Self {
            engine: Engine::new(Arc::new(controller.clone()), publisher.clone(), settings),
            controller,
            publisher,
            documents,
            updates: None,
        }
    }

    /// The MQTT connection comes up.
    pub(crate) fn connect(&mut self) {
        self.engine.on_connected();
    }

    /// Reads the controller and handles the first updates; whether that worked.
    pub(crate) async fn attach(&mut self) -> bool {
        self.updates = self.engine.connect().await;
        self.settle().await;
        self.updates.is_some()
    }

    /// Connects MQTT and the controller.
    pub(crate) async fn start(&mut self) {
        self.connect();
        assert!(self.attach().await, "controller not read");
    }

    /// Lets the hub process what the fake controller sent and hands its updates to the
    /// engine, until nothing more arrives.
    pub(crate) async fn settle(&mut self) {
        let Some(updates) = self.updates.as_mut() else {
            return;
        };
        loop {
            for _ in 0..20 {
                tokio::task::yield_now().await;
            }
            let mut received = false;
            while let Ok(update) = updates.try_recv() {
                self.engine.on_update(&update);
                received = true;
            }
            if !received {
                return;
            }
        }
    }

    /// Pushes an event from the controller and handles its updates.
    pub(crate) async fn event(&mut self, event: Value) {
        self.controller.push_event(event);
        self.settle().await;
    }

    /// Sends an MQTT message to the engine and handles the resulting updates.
    pub(crate) async fn message(&mut self, topic: &str, payload: &str) {
        self.engine
            .on_message(topic, payload.as_bytes(), false)
            .await;
        self.settle().await;
    }

    pub(crate) fn device(&self, id: &str) -> Value {
        device(&self.documents, id)
    }

    pub(crate) fn entity(&self, device_id: &str, platform: Platform) -> EntityDescription {
        entity(&self.documents, device_id, platform)
    }
}
