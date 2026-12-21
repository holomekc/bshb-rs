//! Fakes and fixtures shared by the integration tests.

#![allow(dead_code, reason = "not every test uses every helper")]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support: failing loudly is the point"
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use bshb_ha::{Command, EntityDescription, Language, Platform};
use bshb_mqtt::controller::{Controller, ControllerError, Snapshot};
use bshb_mqtt::engine::{Engine, Settings};
use bshb_mqtt::mqtt::{PublishError, Publisher};
use bshb_mqtt::topics::Topics;
use serde_json::{Value, json};

pub(crate) const CONTROLLER: &str = "00-00-00-00-00-01";
pub(crate) const WINDOW: &str = "hdm:ZigBee:0000000000000001";
pub(crate) const PLUG: &str = "hdm:ZigBee:0000000000000005";
pub(crate) const LAMP: &str = "hdm:HUE:1";
pub(crate) const SHUTTER: &str = "hdm:ZigBee:00000000000000f1";
pub(crate) const KEYPAD: &str = "hdm:ZigBee:00000000000000f2";

/// The sanitized installation of `bshb-ha` plus a light, a shutter, a keypad, a scenario
/// and a user-defined state.
pub(crate) fn installation() -> Snapshot {
    let json: Value = serde_json::from_str(include_str!(
        "../../../bshb-ha/tests/fixtures/installation.json"
    ))
    .unwrap();
    let list = |key: &str| json[key].as_array().cloned().unwrap_or_default();
    let mut devices = list("devices");
    let mut services = list("services");
    let device = |id: &str, model: &str, name: &str, ids: &[&str]| {
        json!({"@type": "device", "rootDeviceId": CONTROLLER, "id": id, "deviceModel": model,
               "manufacturer": "BOSCH", "roomId": "hz_1", "name": name, "status": "AVAILABLE",
               "profile": "GENERIC", "deviceServiceIds": ids})
    };
    let service = |device: &str, id: &str, state: Value| json!({"@type": "DeviceServiceData", "id": id, "deviceId": device, "state": state});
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
    services.extend([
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
    ]);
    devices.push(device(
        SHUTTER,
        "MICROMODULE_SHUTTER",
        "Shutter",
        &["ShutterControl"],
    ));
    services.push(service(
        SHUTTER,
        "ShutterControl",
        json!({"@type": "shutterControlState", "level": 0.5, "operationState": "STOPPED"}),
    ));
    devices.push(device(KEYPAD, "SWITCH2", "Switch", &["Keypad"]));
    services.push(keypad_state("UPPER_BUTTON", "PRESS_SHORT", 1));
    Snapshot {
        devices,
        services,
        rooms: list("rooms"),
        scenarios: vec![json!({"@type": "scenario", "id": "sc1", "name": "Good night"})],
        user_defined_states: Some(vec![
            json!({"@type": "userDefinedState", "id": "uds1", "name": "Guests", "state": false}),
        ]),
        information: Some(json!({"version": "10.0.0"})),
    }
}

pub(crate) fn keypad_state(key: &str, press: &str, timestamp: i64) -> Value {
    json!({"@type": "DeviceServiceData", "id": "Keypad", "deviceId": KEYPAD,
           "state": {"@type": "keypadState", "keyName": key, "eventType": press,
                     "eventTimestamp": timestamp}})
}

/// The first entity of `platform` of a device.
pub(crate) fn entity(
    snapshot: &Snapshot,
    device_id: &str,
    platform: Platform,
) -> EntityDescription {
    let device = snapshot
        .devices
        .iter()
        .find(|d| d["id"] == device_id)
        .unwrap();
    bshb_ha::entities(device, &snapshot.services)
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

#[derive(Debug, Default)]
struct ControllerState {
    snapshot: Snapshot,
    snapshots: usize,
    fail_snapshots: bool,
    fail_commands: bool,
    executed: Vec<Command>,
}

/// Serves a snapshot and records commands; clones share the state.
#[derive(Debug, Clone, Default)]
pub(crate) struct FakeController(Arc<Mutex<ControllerState>>);

impl FakeController {
    pub(crate) fn update(&self, f: impl FnOnce(&mut Snapshot)) {
        f(&mut self.0.lock().unwrap().snapshot);
    }
    pub(crate) fn snapshots(&self) -> usize {
        self.0.lock().unwrap().snapshots
    }
    pub(crate) fn executed(&self) -> Vec<Command> {
        self.0.lock().unwrap().executed.clone()
    }
    pub(crate) fn fail_snapshots(&self, fail: bool) {
        self.0.lock().unwrap().fail_snapshots = fail;
    }
    pub(crate) fn fail_commands(&self, fail: bool) {
        self.0.lock().unwrap().fail_commands = fail;
    }
}

impl Controller for FakeController {
    async fn snapshot(&self) -> Result<Snapshot, ControllerError> {
        let mut state = self.0.lock().unwrap();
        state.snapshots += 1;
        if state.fail_snapshots {
            return Err(ControllerError("unreachable".into()));
        }
        Ok(state.snapshot.clone())
    }

    async fn execute(&self, command: &Command) -> Result<(), ControllerError> {
        let mut state = self.0.lock().unwrap();
        state.executed.push(command.clone());
        if state.fail_commands {
            return Err(ControllerError("HTTP 500".into()));
        }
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
    }
}

pub(crate) struct Harness {
    pub(crate) engine: Engine<FakeController, FakePublisher>,
    pub(crate) controller: FakeController,
    pub(crate) publisher: FakePublisher,
}

impl Harness {
    pub(crate) fn new(snapshot: Snapshot) -> Self {
        Self::with_settings(snapshot, |_| {})
    }

    pub(crate) fn with_settings(snapshot: Snapshot, f: impl FnOnce(&mut Settings)) -> Self {
        let controller = FakeController::default();
        controller.update(|s| *s = snapshot);
        let publisher = FakePublisher::default();
        let mut settings = settings();
        f(&mut settings);
        Self {
            engine: Engine::new(controller.clone(), publisher.clone(), settings),
            controller,
            publisher,
        }
    }

    pub(crate) fn connect(&mut self) {
        self.engine.on_connected();
    }

    /// Connects and reads the first snapshot.
    pub(crate) async fn start(&mut self) {
        self.connect();
        self.engine.refresh().await;
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        self.controller.0.lock().unwrap().snapshot.clone()
    }

    pub(crate) fn device(&self, id: &str) -> Value {
        self.snapshot()
            .devices
            .into_iter()
            .find(|d| d["id"] == id)
            .unwrap()
    }
}
