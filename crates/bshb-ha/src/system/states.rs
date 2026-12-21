//! Latest documents of the system sources, kept current by long-poll events.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{
    AIR_PURITY_GUARDIAN, AUTOMATION_RULES, HEAT_SURPLUS, INTRUSION_PROFILES, INTRUSION_SYSTEM,
    MESSAGES, MOTION_LIGHTS, OPEN_WINDOWS, SMOKE_SYSTEM, TEMPERATURE_DROP, WATER_ALARM,
};
use crate::model::{Command, CommandError, EntityDescription, HaCommand};
use crate::states::ServiceStates;

/// Latest documents of the [`system_sources`](super::system_sources), keyed by path.
///
/// An absent path means the feature does not exist on this controller (or was not read yet).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemStates {
    docs: BTreeMap<String, Value>,
}

/// How a long-poll `@type` changes the documents.
enum Change {
    /// Replace the whole document of a path.
    Replace(&'static str),
    /// Set one field of the document of a path.
    Field(&'static str, &'static str),
    /// Insert, replace or (with `deleted: true`) remove the list item whose key field matches.
    Item(&'static str, &'static str),
}

fn change(type_name: &str) -> Option<Change> {
    Some(match type_name {
        "systemState" => Change::Replace(INTRUSION_SYSTEM),
        "armingState" => Change::Field(INTRUSION_SYSTEM, "armingState"),
        "alarmState" => Change::Field(INTRUSION_SYSTEM, "alarmState"),
        "activeConfigurationProfile" => {
            Change::Field(INTRUSION_SYSTEM, "activeConfigurationProfile")
        }
        "securityGapState" => Change::Field(INTRUSION_SYSTEM, "securityGapState"),
        "systemAvailabilityState" => Change::Field(INTRUSION_SYSTEM, "systemAvailability"),
        "configurationProfile" => Change::Item(INTRUSION_PROFILES, "id"),
        "message" => Change::Item(MESSAGES, "id"),
        "waterAlarmSystemState" => Change::Replace(WATER_ALARM),
        "smoke:SystemState" => Change::Replace(SMOKE_SYSTEM),
        "smoke:SystemAvailabilityState" => Change::Field(SMOKE_SYSTEM, "systemAvailability"),
        "heatSurplusServiceStatus" => Change::Replace(HEAT_SURPLUS),
        "automationRule" => Change::Item(AUTOMATION_RULES, "id"),
        "motionlight" => Change::Item(MOTION_LIGHTS, "id"),
        "airPurityGuardian" => Change::Item(AIR_PURITY_GUARDIAN, "id"),
        "roomTemperatureDropService" => Change::Item(TEMPERATURE_DROP, "roomId"),
        _ => return None,
    })
}

/// Paths to re-read after the long-poll result `event`, for sources the controller derives
/// from device states without sending events of their own (open doors and windows).
pub fn refresh_after(event: &Value) -> &'static [&'static str] {
    let service = event.get("id").and_then(Value::as_str);
    match (event.get("@type").and_then(Value::as_str), service) {
        (Some("DeviceServiceData"), Some("ShutterContact" | "Bypass")) => &[OPEN_WINDOWS],
        _ => &[],
    }
}

impl SystemStates {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores the response of `GET path`. `2xx` with a body sets the document; `400`, `403`,
    /// `404`, `405`, `501`, `503` or an empty (`null`) body mark the feature as absent; other
    /// statuses (e.g. transient errors) keep the last document. Returns whether it changed.
    pub fn insert_source(&mut self, path: &str, status: u16, body: Value) -> bool {
        match status {
            200..=299 if !body.is_null() => self.set(path, body),
            200..=299 | 400 | 403 | 404 | 405 | 501 | 503 => self.docs.remove(path).is_some(),
            _ => false,
        }
    }

    /// Applies a long-poll result object (`@type` `armingState`, `securityGapState`,
    /// `message`, `automationRule`, …). Unknown `@type`s are ignored. Returns whether a
    /// document changed.
    pub fn apply_event(&mut self, event: &Value) -> bool {
        let Some(change) = event.get("@type").and_then(Value::as_str).and_then(change) else {
            return false;
        };
        match change {
            Change::Replace(path) => self.set(path, event.clone()),
            Change::Field(path, field) => {
                let doc = self
                    .docs
                    .entry(path.to_owned())
                    .or_insert_with(|| Value::Object(Map::new()));
                if !doc.is_object() {
                    *doc = Value::Object(Map::new());
                }
                let Some(object) = doc.as_object_mut() else {
                    return false;
                };
                object.insert(field.to_owned(), event.clone()) != Some(event.clone())
            }
            Change::Item(path, key) => self.upsert(path, key, event),
        }
    }

    /// The document of `path`, if the feature is present.
    pub fn get(&self, path: &str) -> Option<&Value> {
        self.docs.get(path)
    }

    /// All documents as [`ServiceStates`] (keys are the paths), for [`value`](crate::value)
    /// of controller entities.
    pub fn service_states(&self) -> ServiceStates<'_> {
        let mut states = ServiceStates::new();
        self.merge_into(&mut states);
        states
    }

    /// Adds all documents to a device's `states` (for room entities that also read system
    /// sources, e.g. the heating schedule select).
    pub fn merge_into<'a>(&'a self, states: &mut ServiceStates<'a>) {
        for (path, doc) in &self.docs {
            states.insert(path, doc);
        }
    }

    /// Requests for `cmd` on any entity (system or device), using the current documents where
    /// a controller resource is rewritten as a whole.
    pub fn command(
        &self,
        entity: &EntityDescription,
        cmd: &HaCommand,
    ) -> Result<Vec<Command>, CommandError> {
        if super::handles(entity) {
            super::command(entity, cmd, Some(self))
        } else {
            crate::command(entity, cmd)
        }
    }

    fn set(&mut self, path: &str, doc: Value) -> bool {
        self.docs.insert(path.to_owned(), doc.clone()) != Some(doc)
    }

    fn upsert(&mut self, path: &str, key: &str, item: &Value) -> bool {
        let Some(id) = item.get(key).and_then(Value::as_str) else {
            return false;
        };
        let deleted = item.get("deleted").and_then(Value::as_bool) == Some(true);
        let doc = self
            .docs
            .entry(path.to_owned())
            .or_insert_with(|| Value::Array(Vec::new()));
        if !doc.is_array() {
            *doc = Value::Array(Vec::new());
        }
        let Some(list) = doc.as_array_mut() else {
            return false;
        };
        let position = list
            .iter()
            .position(|i| i.get(key).and_then(Value::as_str) == Some(id));
        match (position, deleted) {
            (Some(index), true) => {
                list.remove(index);
                true
            }
            (None, true) => false,
            (Some(index), false) => {
                let changed = list[index] != *item;
                list[index] = item.clone();
                changed
            }
            (None, false) => {
                list.push(item.clone());
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn statuses_decide_presence() {
        let mut s = SystemStates::new();
        assert!(s.insert_source("/heatsurplus/status", 200, json!({"active": false})));
        assert!(!s.insert_source("/heatsurplus/status", 200, json!({"active": false})));
        assert!(s.get("/heatsurplus/status").is_some());
        // transient error keeps the document
        assert!(!s.insert_source("/heatsurplus/status", 500, Value::Null));
        assert!(s.get("/heatsurplus/status").is_some());
        for status in [404, 403, 503] {
            s.insert_source("/heatsurplus/status", 200, json!({}));
            assert!(s.insert_source("/heatsurplus/status", status, Value::Null));
            assert!(s.get("/heatsurplus/status").is_none());
        }
        s.insert_source("/motionlights", 200, json!([]));
        assert!(s.insert_source("/motionlights", 204, Value::Null));
        assert!(s.get("/motionlights").is_none());
    }

    #[test]
    fn intrusion_events_patch_the_system_state() {
        let mut s = SystemStates::new();
        s.insert_source(
            INTRUSION_SYSTEM,
            200,
            json!({"@type": "systemState", "armingState": {"state": "SYSTEM_DISARMED"}}),
        );
        let arming = json!({"@type": "armingState", "state": "SYSTEM_ARMING", "remainingTimeUntilArmed": 29000});
        assert!(s.apply_event(&arming));
        assert!(!s.apply_event(&arming));
        let gaps = json!({"@type": "securityGapState", "securityGaps": []});
        assert!(s.apply_event(&gaps));
        let doc = s.get(INTRUSION_SYSTEM).cloned().unwrap_or_default();
        assert_eq!(doc["armingState"]["state"], "SYSTEM_ARMING");
        assert_eq!(doc["securityGapState"], gaps);
        assert!(s.apply_event(&json!({"@type": "systemAvailabilityState", "available": false})));
        assert_eq!(
            s.get(INTRUSION_SYSTEM)
                .map(|d| &d["systemAvailability"]["available"]),
            Some(&json!(false))
        );
        // a whole system state replaces everything
        assert!(s.apply_event(&json!({"@type": "systemState"})));
        assert_eq!(
            s.get(INTRUSION_SYSTEM),
            Some(&json!({"@type": "systemState"}))
        );
    }

    #[test]
    fn list_events_upsert_and_delete() {
        let mut s = SystemStates::new();
        s.insert_source(MESSAGES, 200, json!([{"@type": "message", "id": "m1"}]));
        assert!(s.apply_event(&json!({"@type": "message", "id": "m2"})));
        assert!(s.apply_event(&json!({"@type": "message", "id": "m1", "flags": ["STICKY"]})));
        assert!(!s.apply_event(&json!({"@type": "message", "id": "m1", "flags": ["STICKY"]})));
        assert_eq!(
            s.get(MESSAGES).and_then(Value::as_array).map(Vec::len),
            Some(2)
        );
        assert!(s.apply_event(&json!({"@type": "message", "id": "m1", "deleted": true})));
        assert!(!s.apply_event(&json!({"@type": "message", "id": "m9", "deleted": true})));
        assert_eq!(
            s.get(MESSAGES),
            Some(&json!([{"@type": "message", "id": "m2"}]))
        );
        // temperature drop items are keyed by room
        assert!(s.apply_event(&json!({"@type": "roomTemperatureDropService", "roomId": "hz_1"})));
        assert!(s.apply_event(
            &json!({"@type": "roomTemperatureDropService", "roomId": "hz_1", "enabled": true})
        ));
        assert_eq!(
            s.get(TEMPERATURE_DROP)
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(1)
        );
        // a non-list document is replaced by a list
        s.insert_source(AUTOMATION_RULES, 200, json!({"unexpected": true}));
        assert!(s.apply_event(&json!({"@type": "automationRule", "id": "r1"})));
        assert_eq!(
            s.get(AUTOMATION_RULES),
            Some(&json!([{"@type": "automationRule", "id": "r1"}]))
        );
    }

    #[test]
    fn unknown_events_change_nothing() {
        let mut s = SystemStates::new();
        assert!(!s.apply_event(&json!({"@type": "DeviceServiceData", "id": "TemperatureLevel"})));
        assert!(!s.apply_event(&json!({"@type": "somethingNew"})));
        assert!(!s.apply_event(&json!("text")));
        assert!(!s.apply_event(&json!({"@type": "message"})));
        assert_eq!(s, SystemStates::new());
    }

    #[test]
    fn device_events_that_need_a_refresh() {
        let contact =
            json!({"@type": "DeviceServiceData", "id": "ShutterContact", "deviceId": "d"});
        assert_eq!(refresh_after(&contact), [OPEN_WINDOWS]);
        let other = json!({"@type": "DeviceServiceData", "id": "TemperatureLevel"});
        assert!(refresh_after(&other).is_empty());
    }

    #[test]
    fn documents_become_service_states() {
        let mut s = SystemStates::new();
        s.insert_source(HEAT_SURPLUS, 200, json!({"active": true}));
        let states = s.service_states();
        assert_eq!(states.get(HEAT_SURPLUS), Some(&json!({"active": true})));
        let device =
            vec![json!({"id": "RoomClimateControl", "deviceId": "r", "state": {"away": true}})];
        let mut merged = ServiceStates::for_device("r", &device);
        s.merge_into(&mut merged);
        assert!(merged.get("RoomClimateControl").is_some());
        assert!(merged.get(HEAT_SURPLUS).is_some());
    }
}
