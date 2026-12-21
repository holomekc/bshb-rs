//! Lookup of service states of one device.

use std::collections::BTreeMap;

use serde_json::Value;

static NULL: Value = Value::Null;

/// Service states of one device, keyed by service id.
///
/// A service that is present without a `state` (e.g. `BatteryLevel` without faults) maps to
/// `null`. Scenarios and user-defined states use the keys listed in
/// [`EntityDescription::sources`](crate::EntityDescription::sources).
#[derive(Debug, Clone, Default)]
pub struct ServiceStates<'a> {
    states: BTreeMap<&'a str, &'a Value>,
    faults: BTreeMap<&'a str, &'a Value>,
    now: Option<u64>,
}

impl<'a> ServiceStates<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Collects the states of `device_id` from `DeviceServiceData` documents (`/services` or
    /// long polling results). Documents of other devices are ignored.
    pub fn for_device(device_id: &str, services: &'a [Value]) -> Self {
        let mut states = Self::new();
        for service in services {
            if service.get("deviceId").and_then(Value::as_str) == Some(device_id) {
                states.insert_service(service);
            }
        }
        states
    }

    /// Sets state and faults of one `DeviceServiceData` document, replacing earlier values.
    pub fn insert_service(&mut self, service: &'a Value) {
        if let Some(id) = service.get("id").and_then(Value::as_str) {
            self.states
                .insert(id, service.get("state").unwrap_or(&NULL));
            self.faults
                .insert(id, service.get("faults").unwrap_or(&NULL));
        }
    }

    /// Sets the state object of `key` (a service id or another source key).
    pub fn insert(&mut self, key: &'a str, state: &'a Value) {
        self.states.insert(key, state);
    }

    /// The current time (milliseconds since the epoch) for values that depend on it, such as
    /// motion that turns off after a hold time (see [`expires_at`](crate::expires_at)). Without
    /// it such values are unknown.
    pub fn set_now(&mut self, epoch_millis: u64) {
        self.now = Some(epoch_millis);
    }

    pub(crate) fn now(&self) -> Option<u64> {
        self.now
    }

    /// State of `key`; `Some(null)` when the service is present without state.
    pub fn get(&self, key: &str) -> Option<&'a Value> {
        self.states.get(key).copied()
    }

    /// The document-level `faults` of `key`, `null` when there are none.
    pub(crate) fn faults(&self, key: &str) -> &'a Value {
        self.faults.get(key).copied().unwrap_or(&NULL)
    }

    pub(crate) fn field(&self, key: &str, field: &str) -> Option<&'a Value> {
        self.get(key)
            .and_then(|s| s.get(field))
            .filter(|v| !v.is_null())
    }

    pub(crate) fn number(&self, key: &str, field: &str) -> Option<f64> {
        self.field(key, field).and_then(as_number)
    }

    pub(crate) fn text(&self, key: &str, field: &str) -> Option<&'a str> {
        self.field(key, field).and_then(Value::as_str)
    }

    pub(crate) fn flag(&self, key: &str, field: &str) -> Option<bool> {
        self.field(key, field).and_then(Value::as_bool)
    }
}

/// Numbers are sometimes sent as strings (e.g. older shutter controls report `"0.500"`).
pub(crate) fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn collects_states_of_one_device() {
        let services = vec![
            json!({"id": "TemperatureLevel", "deviceId": "a", "state": {"temperature": 20.5}}),
            json!({"id": "TemperatureLevel", "deviceId": "b", "state": {"temperature": 9.0}}),
            json!({"id": "BatteryLevel", "deviceId": "a"}),
            json!({"deviceId": "a"}),
        ];
        let states = ServiceStates::for_device("a", &services);
        assert_eq!(states.number("TemperatureLevel", "temperature"), Some(20.5));
        assert_eq!(states.get("BatteryLevel"), Some(&Value::Null));
        assert_eq!(states.get("Missing"), None);
        assert_eq!(states.field("BatteryLevel", "faults"), None);
    }

    #[test]
    fn numbers_may_be_strings() {
        assert_eq!(as_number(&json!("0.500")), Some(0.5));
        assert_eq!(as_number(&json!(3)), Some(3.0));
        assert_eq!(as_number(&json!("x")), None);
        assert_eq!(as_number(&json!(true)), None);
    }

    #[test]
    fn insert_overrides() {
        let a = json!({"state": true});
        let mut states = ServiceStates::new();
        states.insert("userdefinedstate:1", &a);
        assert_eq!(states.flag("userdefinedstate:1", "state"), Some(true));
        assert_eq!(states.text("userdefinedstate:1", "state"), None);
    }
}
