//! Decodes the (sanitized) recordings of a real controller in `tests/data/`.

#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions"
)]

use bshb_model::types::{Information, UserDefinedState};
use bshb_model::{
    Device, Event, IntrusionSystemState, Message, Room, Scenario, ServiceData, ServiceState,
    service_meta,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn load(name: &str) -> Value {
    let path = format!("{}/tests/data/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap()
}

/// Numbers compared by value: `17` and `17.0` are the same on the wire.
fn normalize(value: Value) -> Value {
    match value {
        Value::Number(n) => n
            .as_f64()
            .and_then(serde_json::Number::from_f64)
            .map_or(Value::Number(n), Value::Number),
        Value::Array(items) => Value::Array(items.into_iter().map(normalize).collect()),
        Value::Object(map) => {
            Value::Object(map.into_iter().map(|(k, v)| (k, normalize(v))).collect())
        }
        other => other,
    }
}

/// Decodes every element and checks that it serializes back to the same JSON.
fn decode_all<T: DeserializeOwned + Serialize>(name: &str) -> Vec<T> {
    let Value::Array(items) = load(name) else {
        panic!("{name} is not an array")
    };
    items
        .into_iter()
        .map(|raw| {
            let decoded: T = serde_json::from_value(raw.clone())
                .unwrap_or_else(|e| panic!("{name}: {e}: {raw}"));
            assert_eq!(
                normalize(serde_json::to_value(&decoded).unwrap()),
                normalize(raw),
                "{name}: round trip"
            );
            decoded
        })
        .collect()
}

fn assert_known_state(data: &ServiceData) {
    let Some(state) = &data.state else { return };
    let Some(meta) = service_meta(&data.id) else {
        return;
    };
    assert!(
        !matches!(state, ServiceState::Unknown { .. }),
        "{}: state decoded as Unknown: {state:?}",
        data.id
    );
    assert_eq!(state.meta().map(|m| m.id), Some(meta.id), "{}", data.id);
    let extra = state.extra().unwrap();
    for field in meta.fields {
        assert!(
            !extra.contains_key(field.name),
            "{}: schema field `{}` did not fit: {:?}",
            data.id,
            field.name,
            extra.get(field.name)
        );
    }
}

#[test]
fn devices() {
    let devices: Vec<Device> = decode_all("devices");
    assert!(!devices.is_empty());
    for device in &devices {
        let model = device.device_model.as_ref().unwrap();
        assert!(!model.is_unknown(), "{}: unknown model {model}", device.id);
        let status = device.status.as_ref().unwrap();
        assert!(
            !status.is_unknown(),
            "{}: unknown status {status}",
            device.id
        );
    }
}

#[test]
fn services() {
    let services: Vec<ServiceData> = decode_all("services");
    assert!(services.iter().any(|data| data.state.is_some()));
    for data in &services {
        assert!(
            service_meta(&data.id).is_some(),
            "service {} not in the schema",
            data.id
        );
        assert_known_state(data);
    }
}

#[test]
fn rooms_messages_scenarios() {
    let rooms: Vec<Room> = decode_all("rooms");
    assert!(rooms.iter().all(|room| room.name.is_some()));
    let messages: Vec<Message> = decode_all("messages");
    assert!(messages.iter().all(|m| m.message_code.is_some()));
    let _: Vec<Scenario> = decode_all("scenarios");
    let _: Vec<UserDefinedState> = decode_all("userdefinedstates");
}

#[test]
fn intrusion_system() {
    let raw = load("intrusion_system");
    let state: IntrusionSystemState = serde_json::from_value(raw.clone()).unwrap();
    let arming = state.arming_state.as_ref().unwrap();
    assert_eq!(arming.state.as_ref().unwrap().as_str(), "SYSTEM_ARMED");
    let alarm = state.alarm_state.as_ref().unwrap();
    assert!(!alarm.value.as_ref().unwrap().is_unknown());
    assert!(state.active_configuration_profile.is_some());
    assert_eq!(
        normalize(serde_json::to_value(&state).unwrap()),
        normalize(raw)
    );
}

#[test]
fn information() {
    let raw = load("information");
    let info: Information = serde_json::from_value(raw.clone()).unwrap();
    assert!(!info.update_state.as_ref().unwrap().is_unknown());
    assert!(info.extra.is_empty(), "{:?}", info.extra);
    assert_eq!(serde_json::to_value(&info).unwrap(), raw);
}

#[test]
fn long_poll_results() {
    let Value::Array(polls) = load("rpc_longpoll") else {
        panic!("not an array")
    };
    let mut count = 0;
    for poll in polls {
        let Value::Array(responses) = poll else {
            panic!("not an array")
        };
        for response in responses {
            let Value::Array(results) = response["result"].clone() else {
                panic!("no result")
            };
            for raw in results {
                let event: Event = serde_json::from_value(raw.clone()).unwrap();
                let Event::DeviceServiceData(data) = &event else {
                    panic!("unexpected event {event:?}")
                };
                assert_known_state(data);
                assert_eq!(
                    normalize(serde_json::to_value(&event).unwrap()),
                    normalize(raw)
                );
                count += 1;
            }
        }
    }
    assert!(count > 0);
}
