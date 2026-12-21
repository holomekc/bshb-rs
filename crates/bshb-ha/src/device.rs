//! Home Assistant device registry entries.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Model of the controller device that all other devices are attached to (`via_device`).
pub const CONTROLLER_MODEL: &str = "SMART_HOME_CONTROLLER";

/// Home Assistant device registry information of an SHC device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HaDevice {
    /// SHC device id; also the only identifier.
    pub id: String,
    pub identifiers: Vec<String>,
    pub name: String,
    pub manufacturer: String,
    /// SHC device model, e.g. `TRV_GEN2`.
    pub model: Option<String>,
    pub serial_number: Option<String>,
    pub sw_version: Option<String>,
    /// Name of the SHC room of the device.
    pub suggested_area: Option<String>,
    /// Id of the device it is attached to: the parent device the controller sets
    /// (`parentDeviceId`, e.g. the room climate control of a thermostat), else the controller.
    pub via_device: Option<String>,
}

/// Device registry entry of an SHC device (`/devices` document). `rooms` is the `/rooms`
/// list used to resolve the area. Returns `None` when the document has no id.
pub fn ha_device(device: &Value, rooms: &[Value]) -> Option<HaDevice> {
    let id = text(device, "id")?;
    let model = text(device, "deviceModel");
    let room_name = text(device, "roomId").and_then(|room_id| {
        rooms
            .iter()
            .find(|r| text(r, "id") == Some(room_id))
            .and_then(|r| text(r, "name"))
    });
    let raw_name = text(device, "name").unwrap_or(id);
    let name = match placeholder(raw_name) {
        Some(_) if model == Some("ROOM_CLIMATE_CONTROL") && room_name.is_some() => {
            room_name.unwrap_or(raw_name).to_owned()
        }
        Some(inner) => humanize(inner),
        None => raw_name.to_owned(),
    };
    let serial_number = text(device, "serial")
        .filter(|s| *s != id && !s.is_empty())
        .map(str::to_owned);
    Some(HaDevice {
        id: id.to_owned(),
        identifiers: vec![id.to_owned()],
        name,
        manufacturer: manufacturer(text(device, "manufacturer").unwrap_or("BOSCH")),
        model: model.map(str::to_owned),
        serial_number,
        sw_version: None,
        suggested_area: room_name.map(str::to_owned),
        via_device: ["parentDeviceId", "rootDeviceId"]
            .into_iter()
            .filter_map(|key| text(device, key))
            .find(|via| *via != id && !via.is_empty())
            .map(str::to_owned),
    })
}

/// Device registry entry of the controller itself. `root_device_id` is the `rootDeviceId` of
/// the devices, `information` the optional `/information` document (software version).
pub fn controller_device(root_device_id: &str, information: Option<&Value>) -> HaDevice {
    HaDevice {
        id: root_device_id.to_owned(),
        identifiers: vec![root_device_id.to_owned()],
        name: "Smart Home Controller".to_owned(),
        manufacturer: "Bosch".to_owned(),
        model: Some(CONTROLLER_MODEL.to_owned()),
        serial_number: None,
        sw_version: information
            .and_then(|i| text(i, "version"))
            .map(str::to_owned),
        suggested_area: None,
        via_device: None,
    }
}

/// Whether the device is reachable (`status` is `AVAILABLE`).
pub fn is_available(device: &Value) -> bool {
    text(device, "status") == Some("AVAILABLE")
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// Virtual devices are named like `-RoomClimateControl-`.
fn placeholder(name: &str) -> Option<&str> {
    name.strip_prefix('-')
        .and_then(|n| n.strip_suffix('-'))
        .filter(|n| !n.is_empty())
}

/// `IntrusionDetectionSystem` → `Intrusion Detection System`.
fn humanize(camel: &str) -> String {
    let mut out = String::with_capacity(camel.len() + 4);
    for (i, c) in camel.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// `BOSCH` → `Bosch`; mixed-case names are kept.
fn manufacturer(raw: &str) -> String {
    if raw.chars().any(char::is_lowercase) {
        return raw.to_owned();
    }
    let mut chars = raw.chars();
    chars.next().map_or_else(String::new, |first| {
        first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn rooms() -> Vec<Value> {
        vec![json!({"@type": "room", "id": "hz_1", "name": "Living room"})]
    }

    #[test]
    fn regular_device() {
        let device = json!({
            "@type": "device", "rootDeviceId": "00-00-00-00-00-01", "id": "hdm:ZigBee:0000000000000001",
            "manufacturer": "BOSCH", "roomId": "hz_1", "deviceModel": "TRV_GEN2",
            "serial": "0000000000000001", "name": "Radiator", "status": "AVAILABLE"
        });
        let d = ha_device(&device, &rooms()).expect("device");
        assert_eq!(d.id, "hdm:ZigBee:0000000000000001");
        assert_eq!(d.identifiers, ["hdm:ZigBee:0000000000000001"]);
        assert_eq!(d.name, "Radiator");
        assert_eq!(d.manufacturer, "Bosch");
        assert_eq!(d.model.as_deref(), Some("TRV_GEN2"));
        assert_eq!(d.serial_number.as_deref(), Some("0000000000000001"));
        assert_eq!(d.suggested_area.as_deref(), Some("Living room"));
        assert_eq!(d.via_device.as_deref(), Some("00-00-00-00-00-01"));
        assert!(is_available(&device));
    }

    #[test]
    fn room_climate_control_is_named_after_its_room() {
        let device = json!({
            "rootDeviceId": "00-00-00-00-00-01", "id": "roomClimateControl_hz_1", "roomId": "hz_1",
            "deviceModel": "ROOM_CLIMATE_CONTROL", "serial": "roomClimateControl_hz_1",
            "name": "-RoomClimateControl-", "status": "AVAILABLE"
        });
        let d = ha_device(&device, &rooms()).expect("device");
        assert_eq!(d.name, "Living room");
        assert_eq!(d.serial_number, None);
        assert_eq!(d.manufacturer, "Bosch");
    }

    #[test]
    fn via_device_is_the_parent_device_if_the_controller_sets_one() {
        let thermostat = |parent: Value| {
            json!({
                "rootDeviceId": "00-00-00-00-00-01", "id": "hdm:ZigBee:0000000000000002",
                "deviceModel": "TRV_GEN2", "name": "Radiator", "parentDeviceId": parent
            })
        };
        let via = |device: &Value| ha_device(device, &rooms()).expect("device").via_device;
        assert_eq!(
            via(&thermostat(json!("roomClimateControl_hz_1"))).as_deref(),
            Some("roomClimateControl_hz_1")
        );
        for missing in [json!(null), json!(""), json!("hdm:ZigBee:0000000000000002")] {
            assert_eq!(
                via(&thermostat(missing)).as_deref(),
                Some("00-00-00-00-00-01")
            );
        }
    }

    #[test]
    fn virtual_devices_get_readable_names() {
        let device = json!({
            "rootDeviceId": "00-00-00-00-00-01", "id": "intrusionDetectionSystem",
            "deviceModel": "INTRUSION_DETECTION_SYSTEM", "name": "-IntrusionDetectionSystem-",
            "status": "UNAVAILABLE", "manufacturer": "Philips Hue"
        });
        let d = ha_device(&device, &[]).expect("device");
        assert_eq!(d.name, "Intrusion Detection System");
        assert_eq!(d.suggested_area, None);
        assert_eq!(d.manufacturer, "Philips Hue");
        assert!(!is_available(&device));
        // room climate without known room keeps a readable name
        let rcc = json!({"id": "roomClimateControl_hz_9", "deviceModel": "ROOM_CLIMATE_CONTROL", "name": "-RoomClimateControl-", "roomId": "hz_9"});
        assert_eq!(
            ha_device(&rcc, &rooms()).expect("device").name,
            "Room Climate Control"
        );
    }

    #[test]
    fn device_without_id_is_skipped() {
        assert_eq!(ha_device(&json!({"name": "x"}), &[]), None);
        assert_eq!(ha_device(&json!("garbage"), &[]), None);
    }

    #[test]
    fn controller() {
        let info = json!({"version": "10.0.0"});
        let c = controller_device("00-00-00-00-00-01", Some(&info));
        assert_eq!(c.identifiers, ["00-00-00-00-00-01"]);
        assert_eq!(c.sw_version.as_deref(), Some("10.0.0"));
        assert_eq!(c.via_device, None);
        assert_eq!(controller_device("x", None).sw_version, None);
    }
}
