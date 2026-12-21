//! Long-poll events.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::types::TypedObject;
use crate::wire::{self, DecodeError};
use crate::{Device, Message, Room, Scenario, ServiceData};

/// One item of a long-poll result, discriminated by its `@type`.
///
/// Decoding never fails: an object with an unknown `@type`, or one that lacks a field its model
/// requires, becomes [`Event::Unknown`] with the raw JSON.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "events are handled one at a time"
)]
pub enum Event {
    /// `DeviceServiceData`: a service state changed.
    DeviceServiceData(ServiceData),
    /// `device`: a device was added, changed or deleted.
    Device(Device),
    /// `room`: a room was added, changed or deleted.
    Room(Room),
    /// `message`: a message was added or changed.
    Message(Message),
    /// `scenario`: a scenario was added, changed or deleted.
    Scenario(Scenario),
    /// Any other `@type` described in the schema (e.g. intrusion system states).
    Other(TypedObject),
    /// An object whose `@type` is not known, kept verbatim.
    Unknown {
        /// The `@type`, if the value had one.
        type_name: Option<String>,
        /// The value as received.
        raw: Value,
    },
}

impl Event {
    /// Decodes an event; never fails (see [`Event`]).
    pub fn from_value(value: Value) -> Self {
        match value {
            Value::Object(map) => Self::from_map(map),
            raw => Self::Unknown {
                type_name: None,
                raw,
            },
        }
    }

    /// The `@type` of the event.
    pub fn type_name(&self) -> Option<&str> {
        Some(match self {
            Self::DeviceServiceData(_) => ServiceData::TYPE_NAME,
            Self::Device(_) => Device::TYPE_NAME,
            Self::Room(_) => Room::TYPE_NAME,
            Self::Message(_) => Message::TYPE_NAME,
            Self::Scenario(_) => Scenario::TYPE_NAME,
            Self::Other(object) => object.type_name(),
            Self::Unknown { type_name, .. } => return type_name.as_deref(),
        })
    }

    fn from_map(map: Map<String, Value>) -> Self {
        let type_name = map
            .get(wire::TYPE_KEY)
            .and_then(Value::as_str)
            .map(str::to_owned);
        // Keep a copy to fall back to when a core model rejects the object.
        let decode = |result: Result<Self, DecodeError>, raw: Map<String, Value>| {
            result.unwrap_or_else(|_| Self::Unknown {
                type_name: type_name.clone(),
                raw: Value::Object(raw),
            })
        };
        match type_name.as_deref() {
            Some(ServiceData::TYPE_NAME) => decode(
                ServiceData::from_map(map.clone()).map(Self::DeviceServiceData),
                map,
            ),
            Some(Device::TYPE_NAME) => decode(Device::from_map(map.clone()).map(Self::Device), map),
            Some(Room::TYPE_NAME) => decode(Room::from_map(map.clone()).map(Self::Room), map),
            Some(Message::TYPE_NAME) => {
                decode(Message::from_map(map.clone()).map(Self::Message), map)
            }
            Some(Scenario::TYPE_NAME) => {
                decode(Scenario::from_map(map.clone()).map(Self::Scenario), map)
            }
            _ => match TypedObject::from_map(map) {
                Ok(object) => Self::Other(object),
                Err(map) => Self::Unknown {
                    type_name,
                    raw: Value::Object(map),
                },
            },
        }
    }
}

impl Serialize for Event {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::DeviceServiceData(value) => value.serialize(serializer),
            Self::Device(value) => value.serialize(serializer),
            Self::Room(value) => value.serialize(serializer),
            Self::Message(value) => value.serialize(serializer),
            Self::Scenario(value) => value.serialize(serializer),
            Self::Other(value) => value.serialize(serializer),
            Self::Unknown { raw, .. } => raw.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Event {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Value::deserialize(deserializer).map(Self::from_value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ServiceState;
    use serde_json::json;

    #[test]
    fn decodes_service_data() {
        let event = Event::from_value(json!({
            "@type": "DeviceServiceData", "id": "TemperatureLevel", "deviceId": "d1",
            "state": {"@type": "temperatureLevelState", "temperature": 17}
        }));
        let Event::DeviceServiceData(data) = &event else {
            panic!("{event:?}")
        };
        assert!(matches!(
            data.state,
            Some(ServiceState::TemperatureLevel(_))
        ));
        assert_eq!(event.type_name(), Some("DeviceServiceData"));
    }

    #[test]
    fn decodes_core_objects() {
        assert!(matches!(
            Event::from_value(json!({"@type": "device", "id": "d1"})),
            Event::Device(_)
        ));
        assert!(matches!(
            Event::from_value(json!({"@type": "room", "id": "hz_1"})),
            Event::Room(_)
        ));
        assert!(matches!(
            Event::from_value(json!({"@type": "message", "id": "m1"})),
            Event::Message(_)
        ));
        assert!(matches!(
            Event::from_value(json!({"@type": "scenario", "id": "s1"})),
            Event::Scenario(_)
        ));
    }

    #[test]
    fn decodes_schema_types() {
        let event = Event::from_value(json!({"@type": "armingState", "state": "SYSTEM_ARMED"}));
        assert!(
            matches!(event, Event::Other(TypedObject::ArmingState(_))),
            "{event:?}"
        );
        assert_eq!(event.type_name(), Some("armingState"));
    }

    #[test]
    fn unknown_types_are_kept() {
        let raw = json!({"@type": "somethingNew", "a": 1});
        let event = Event::from_value(raw.clone());
        assert_eq!(
            event,
            Event::Unknown {
                type_name: Some("somethingNew".to_owned()),
                raw: raw.clone()
            }
        );
        assert_eq!(serde_json::to_value(&event).unwrap(), raw);
    }

    #[test]
    fn invalid_core_objects_are_kept() {
        let raw = json!({"@type": "device", "name": "no id"});
        let event: Event = serde_json::from_value(raw.clone()).unwrap();
        assert!(matches!(event, Event::Unknown { .. }));
        assert_eq!(serde_json::to_value(&event).unwrap(), raw);
    }

    #[test]
    fn non_objects_are_kept() {
        assert_eq!(
            Event::from_value(json!(3)),
            Event::Unknown {
                type_name: None,
                raw: json!(3)
            }
        );
    }
}
