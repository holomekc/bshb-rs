//! `DeviceServiceData`: the state, faults and operations of one service of one device.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::ServiceState;
use crate::meta::StateModel;
use crate::wire::{self, DecodeError, Reader, Writer};

string_enum! {
    /// Kind of a [`Fault`].
    pub enum FaultType {
        /// The battery is low.
        LowBattery => "LOW_BATTERY",
        /// The battery is critically low.
        CriticallyLowBattery => "CRITICALLY_LOW_BATTERY",
    }
}

string_enum! {
    /// Severity of a [`Fault`].
    pub enum FaultCategory {
        /// A warning.
        Warning => "WARNING",
        /// An error.
        Error => "ERROR",
    }
}

/// How low a battery is, derived from the faults of a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BatteryLow {
    /// `LOW_BATTERY`.
    Low,
    /// `CRITICALLY_LOW_BATTERY`.
    CriticallyLow,
}

/// One fault reported for a service.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fault {
    /// Kind of the fault.
    pub r#type: Option<FaultType>,
    /// Severity of the fault.
    pub category: Option<FaultCategory>,
    /// Where the fault comes from.
    pub source: Option<String>,
    /// Fields not modelled here, kept verbatim.
    pub extra: Map<String, Value>,
}

impl Fault {
    fn from_map(map: Map<String, Value>) -> Self {
        let mut reader = Reader::from_map(map, "fault");
        Self {
            r#type: reader.take("type"),
            category: reader.take("category"),
            source: reader.take("source"),
            extra: reader.into_extra(),
        }
    }
}

impl Serialize for Fault {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut writer = Writer::new(&self.extra, None);
        writer.put("type", self.r#type.as_ref());
        writer.put("category", self.category.as_ref());
        writer.put("source", self.source.as_ref());
        writer.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Fault {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        wire::deserialize_object(deserializer, "fault", |map| Ok(Self::from_map(map)))
    }
}

/// The faults of a service (`faults` of a `DeviceServiceData`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Faults {
    /// The reported faults.
    pub entries: Vec<Fault>,
    /// Fields not modelled here, kept verbatim.
    pub extra: Map<String, Value>,
}

impl Faults {
    /// Whether a fault of `kind` is reported.
    pub fn contains(&self, kind: &FaultType) -> bool {
        self.entries
            .iter()
            .any(|fault| fault.r#type.as_ref() == Some(kind))
    }

    /// The battery fault, if any: `CRITICALLY_LOW_BATTERY` wins over `LOW_BATTERY`.
    /// `None` means the battery is fine.
    pub fn low_battery(&self) -> Option<BatteryLow> {
        if self.contains(&FaultType::CriticallyLowBattery) {
            Some(BatteryLow::CriticallyLow)
        } else if self.contains(&FaultType::LowBattery) {
            Some(BatteryLow::Low)
        } else {
            None
        }
    }

    fn from_map(map: Map<String, Value>) -> Self {
        let mut reader = Reader::from_map(map, "faults");
        Self {
            entries: reader.take_vec("entries"),
            extra: reader.into_extra(),
        }
    }
}

impl Serialize for Faults {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut writer = Writer::new(&self.extra, None);
        writer.put_vec("entries", &self.entries);
        writer.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Faults {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        wire::deserialize_object(deserializer, "faults", |map| Ok(Self::from_map(map)))
    }
}

/// A service of a device (`@type` `DeviceServiceData`), as returned by
/// `GET /devices/services` and pushed by long polling.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ServiceData {
    /// Service id, e.g. `PowerSwitch`.
    pub id: String,
    /// Id of the device the service belongs to.
    pub device_id: String,
    /// REST path of the service.
    pub path: Option<String>,
    /// Current state; absent for services without state (e.g. `BatteryLevel`, whose
    /// information is in [`Self::faults`]).
    pub state: Option<ServiceState>,
    /// Reported faults.
    pub faults: Option<Faults>,
    /// Operations currently available.
    pub operations: Vec<String>,
    /// Fields not modelled here, kept verbatim.
    pub extra: Map<String, Value>,
}

impl ServiceData {
    /// `@type` of the object.
    pub const TYPE_NAME: &'static str = "DeviceServiceData";

    /// The battery fault, if any (`None` = battery fine or no battery information).
    pub fn low_battery(&self) -> Option<BatteryLow> {
        self.faults.as_ref().and_then(Faults::low_battery)
    }

    /// The state as the state type of a specific service, if it is one.
    pub fn state_as<T: StateModel>(&self) -> Option<&T> {
        self.state.as_ref().and_then(T::from_service_state)
    }

    pub(crate) fn from_map(map: Map<String, Value>) -> Result<Self, DecodeError> {
        let mut reader = Reader::from_map(map, Self::TYPE_NAME);
        reader.take_type();
        let id: String = reader.take_required("id")?;
        let device_id = reader.take_required("deviceId")?;
        let state = reader
            .take::<Value>("state")
            .map(|state| ServiceState::from_value_for_service(&id, state));
        Ok(Self {
            id,
            device_id,
            path: reader.take("path"),
            state,
            faults: reader.take("faults"),
            operations: reader.take_vec("operations"),
            extra: reader.into_extra(),
        })
    }
}

impl Serialize for ServiceData {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut writer = Writer::new(&self.extra, Some(Self::TYPE_NAME));
        writer.put_value("id", &self.id);
        writer.put_value("deviceId", &self.device_id);
        writer.put("path", self.path.as_ref());
        writer.put("state", self.state.as_ref());
        writer.put("faults", self.faults.as_ref());
        if !self.operations.is_empty() {
            writer.put_vec("operations", &self.operations);
        }
        writer.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ServiceData {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        wire::deserialize_object(deserializer, Self::TYPE_NAME, Self::from_map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::{PowerSwitchState, PowerSwitchSwitchState};
    use serde_json::json;

    fn faults(json: Value) -> Faults {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn critically_low_battery_wins() {
        let faults = faults(json!({"entries": [
            {"type": "LOW_BATTERY", "category": "WARNING"},
            {"type": "CRITICALLY_LOW_BATTERY", "category": "WARNING"},
        ]}));
        assert_eq!(faults.low_battery(), Some(BatteryLow::CriticallyLow));
    }

    #[test]
    fn low_battery_is_detected() {
        let faults = faults(json!({"entries": [{"type": "low_battery", "category": "WARNING"}]}));
        assert_eq!(faults.low_battery(), Some(BatteryLow::Low));
        assert_eq!(faults.entries[0].category, Some(FaultCategory::Warning));
    }

    #[test]
    fn other_faults_are_not_battery_faults() {
        let faults = faults(json!({"entries": [{"type": "SOMETHING_ELSE", "source": "x"}]}));
        assert_eq!(faults.low_battery(), None);
        assert_eq!(
            faults.entries[0].r#type,
            Some(FaultType::Unknown("SOMETHING_ELSE".to_owned()))
        );
    }

    #[test]
    fn one_odd_fault_does_not_hide_the_others() {
        let raw = json!({"entries": [{"type": "LOW_BATTERY"}, "weird"]});
        let faults = faults(raw.clone());
        assert_eq!(faults.low_battery(), Some(BatteryLow::Low));
        assert_eq!(serde_json::to_value(&faults).unwrap(), raw);
    }

    #[test]
    fn missing_faults_mean_battery_ok() {
        let data: ServiceData = serde_json::from_value(
            json!({"@type": "DeviceServiceData", "id": "BatteryLevel", "deviceId": "d1"}),
        )
        .unwrap();
        assert_eq!(data.low_battery(), None);
        assert!(data.state.is_none());
    }

    #[test]
    fn decodes_state_by_service() {
        let raw = json!({
            "@type": "DeviceServiceData",
            "id": "PowerSwitch",
            "deviceId": "hdm:ZigBee:0000000000000001",
            "path": "/devices/hdm:ZigBee:0000000000000001/services/PowerSwitch",
            "state": {"@type": "powerSwitchState", "switchState": "ON", "automaticPowerOffTime": 0},
            "faults": {"entries": [{"type": "LOW_BATTERY", "category": "WARNING"}]},
            "operations": ["x"],
            "future": 1,
        });
        let data: ServiceData = serde_json::from_value(raw.clone()).unwrap();
        let state = data.state_as::<PowerSwitchState>().unwrap();
        assert_eq!(state.switch_state, Some(PowerSwitchSwitchState::On));
        assert_eq!(data.low_battery(), Some(BatteryLow::Low));
        assert_eq!(data.extra.get("future"), Some(&json!(1)));
        assert_eq!(serde_json::to_value(&data).unwrap(), raw);
    }

    #[test]
    fn requires_id_and_device_id() {
        let err = serde_json::from_value::<ServiceData>(json!({"id": "PowerSwitch"})).unwrap_err();
        assert!(err.to_string().contains("deviceId"), "{err}");
    }
}
