//! Devices (`@type` `device`).

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::DeviceModel;
use crate::wire::{self, DecodeError, Reader, Writer};

string_enum! {
    /// Availability of a device.
    pub enum DeviceStatus {
        /// The device is reachable.
        Available => "AVAILABLE",
        /// The device is not reachable.
        Unavailable => "UNAVAILABLE",
    }
}

/// A device, as returned by `GET /devices` and pushed by long polling.
///
/// Virtual devices (rooms' climate control, the intrusion detection system, …) are devices too.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Device {
    /// Device id, e.g. `hdm:ZigBee:<hex>` or `roomClimateControl_<room>`.
    pub id: String,
    /// Device model; see [`DeviceModel::expected_services`].
    pub device_model: Option<DeviceModel>,
    /// Manufacturer, e.g. `BOSCH`.
    pub manufacturer: Option<String>,
    /// Id of the room the device is in.
    pub room_id: Option<String>,
    /// Name given by the user.
    pub name: Option<String>,
    /// Availability.
    pub status: Option<DeviceStatus>,
    /// Ids of the services the device offers.
    pub device_service_ids: Vec<String>,
    /// Id of the parent device, for child devices.
    pub parent_device_id: Option<String>,
    /// Ids of the child devices.
    pub child_device_ids: Vec<String>,
    /// Id of the root device (the controller).
    pub root_device_id: Option<String>,
    /// Serial number.
    pub serial: Option<String>,
    /// Profile, e.g. `REGULAR_WINDOW`.
    pub profile: Option<String>,
    /// Profiles the device supports.
    pub supported_profiles: Vec<String>,
    /// Icon id.
    pub icon_id: Option<String>,
    /// Installation time in milliseconds since the Unix epoch.
    pub installation_timestamp: Option<i64>,
    /// Additional properties (string values).
    pub properties: Option<Map<String, Value>>,
    /// Set in long-poll events when the device was deleted.
    pub deleted: Option<bool>,
    /// Fields not modelled here, kept verbatim.
    pub extra: Map<String, Value>,
}

impl Device {
    /// `@type` of the object.
    pub const TYPE_NAME: &'static str = "device";

    /// Whether the device offers the service `service_id`.
    pub fn has_service(&self, service_id: &str) -> bool {
        self.device_service_ids.iter().any(|id| id == service_id)
    }

    pub(crate) fn from_map(map: Map<String, Value>) -> Result<Self, DecodeError> {
        let mut reader = Reader::from_map(map, Self::TYPE_NAME);
        reader.take_type();
        Ok(Self {
            id: reader.take_required("id")?,
            device_model: reader.take("deviceModel"),
            manufacturer: reader.take("manufacturer"),
            room_id: reader.take("roomId"),
            name: reader.take("name"),
            status: reader.take("status"),
            device_service_ids: reader.take_vec("deviceServiceIds"),
            parent_device_id: reader.take("parentDeviceId"),
            child_device_ids: reader.take_vec("childDeviceIds"),
            root_device_id: reader.take("rootDeviceId"),
            serial: reader.take("serial"),
            profile: reader.take("profile"),
            supported_profiles: reader.take_vec("supportedProfiles"),
            icon_id: reader.take("iconId"),
            installation_timestamp: reader.take_int("installationTimestamp"),
            properties: reader.take("properties"),
            deleted: reader.take("deleted"),
            extra: reader.into_extra(),
        })
    }
}

impl Serialize for Device {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut writer = Writer::new(&self.extra, Some(Self::TYPE_NAME));
        writer.put_value("id", &self.id);
        writer.put("deviceModel", self.device_model.as_ref());
        writer.put("manufacturer", self.manufacturer.as_ref());
        writer.put("roomId", self.room_id.as_ref());
        writer.put("name", self.name.as_ref());
        writer.put("status", self.status.as_ref());
        writer.put_vec("deviceServiceIds", &self.device_service_ids);
        writer.put("parentDeviceId", self.parent_device_id.as_ref());
        writer.put_vec("childDeviceIds", &self.child_device_ids);
        writer.put("rootDeviceId", self.root_device_id.as_ref());
        writer.put("serial", self.serial.as_ref());
        writer.put("profile", self.profile.as_ref());
        writer.put_vec("supportedProfiles", &self.supported_profiles);
        writer.put("iconId", self.icon_id.as_ref());
        writer.put(
            "installationTimestamp",
            self.installation_timestamp.as_ref(),
        );
        writer.put("properties", self.properties.as_ref());
        writer.put("deleted", self.deleted.as_ref());
        writer.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Device {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        wire::deserialize_object(deserializer, Self::TYPE_NAME, Self::from_map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_and_round_trips() {
        let raw = json!({
            "@type": "device",
            "id": "hdm:ZigBee:0000000000000001",
            "deviceModel": "SWD2",
            "manufacturer": "BOSCH",
            "roomId": "hz_1",
            "name": "Window",
            "status": "AVAILABLE",
            "deviceServiceIds": ["ShutterContact", "BatteryLevel"],
            "childDeviceIds": [],
            "supportedProfiles": [],
            "installationTimestamp": 1_700_000_000_000_i64,
            "futureField": {"a": 1},
        });
        let device: Device = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(device.device_model, Some(DeviceModel::Swd2));
        assert_eq!(device.status, Some(DeviceStatus::Available));
        assert!(device.has_service("BatteryLevel"));
        assert_eq!(device.extra.get("futureField"), Some(&json!({"a": 1})));
        assert_eq!(serde_json::to_value(&device).unwrap(), raw);
    }

    #[test]
    fn unknown_model_and_status_are_kept() {
        let device: Device = serde_json::from_value(
            json!({"id": "x", "deviceModel": "NEW_THING", "status": "SLEEPING"}),
        )
        .unwrap();
        assert_eq!(
            device.device_model,
            Some(DeviceModel::Unknown("NEW_THING".to_owned()))
        );
        assert_eq!(
            device.device_model.map(|m| m.expected_services().len()),
            Some(0)
        );
        assert_eq!(
            device.status,
            Some(DeviceStatus::Unknown("SLEEPING".to_owned()))
        );
    }

    #[test]
    fn misfit_lists_are_kept() {
        let raw = json!({"@type": "device", "id": "d", "childDeviceIds": "x",
            "deviceServiceIds": [], "supportedProfiles": []});
        let device: Device = serde_json::from_value(raw.clone()).unwrap();
        assert!(device.child_device_ids.is_empty());
        assert_eq!(serde_json::to_value(&device).unwrap(), raw);
    }

    #[test]
    fn requires_an_id() {
        assert!(serde_json::from_value::<Device>(json!({"name": "x"})).is_err());
    }
}
