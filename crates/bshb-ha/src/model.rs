//! Output types: Home Assistant entity descriptions, values and commands.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Home Assistant entity platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    AlarmControlPanel,
    BinarySensor,
    Button,
    Climate,
    Cover,
    Event,
    Light,
    Number,
    Select,
    Sensor,
    Switch,
    Update,
}

impl Platform {
    /// The Home Assistant domain name, e.g. `binary_sensor`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AlarmControlPanel => "alarm_control_panel",
            Self::BinarySensor => "binary_sensor",
            Self::Button => "button",
            Self::Climate => "climate",
            Self::Cover => "cover",
            Self::Event => "event",
            Self::Light => "light",
            Self::Number => "number",
            Self::Select => "select",
            Self::Sensor => "sensor",
            Self::Switch => "switch",
            Self::Update => "update",
        }
    }
}

/// Sensor state class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateClass {
    Measurement,
    Total,
    TotalIncreasing,
}

/// Entity category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityCategory {
    Config,
    Diagnostic,
}

/// Climate HVAC mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HvacMode {
    Off,
    Heat,
    Cool,
    Auto,
}

/// Climate HVAC action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HvacAction {
    Off,
    Heating,
    Cooling,
    Idle,
}

/// Alarm control panel state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlarmState {
    Disarmed,
    ArmedHome,
    ArmedAway,
    ArmedCustomBypass,
    Arming,
    Pending,
    Triggered,
}

/// Cover state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverState {
    Open,
    Opening,
    Closed,
    Closing,
}

/// Light color mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    Onoff,
    Brightness,
    ColorTemp,
    Rgb,
}

/// Platform specific capabilities of an entity.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Features {
    #[default]
    None,
    Climate {
        hvac_modes: Vec<HvacMode>,
        /// Empty when the device supports no presets.
        preset_modes: Vec<String>,
        min_temp: f64,
        max_temp: f64,
        target_temperature_step: f64,
    },
    AlarmControlPanel {
        arm_home: bool,
        arm_away: bool,
        arm_custom_bypass: bool,
        code_arm_required: bool,
    },
    Cover {
        set_position: bool,
        stop: bool,
    },
    Light {
        color_modes: Vec<ColorMode>,
        min_color_temp_kelvin: Option<u32>,
        max_color_temp_kelvin: Option<u32>,
    },
    Event {
        event_types: Vec<String>,
    },
}

/// Description of one Home Assistant entity.
///
/// Naming follows `has_entity_name`: when `use_device_name` is set the entity is the main
/// feature of its device (name `None`); otherwise `name` (dynamic names such as scenarios),
/// else `translation_key`, else the device class name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityDescription {
    /// Stable unique id: `<device id>_<service id>_<role>`.
    pub unique_id: String,
    pub device_id: String,
    /// Primary SHC service of the entity (pseudo ids for scenarios and user-defined states).
    pub service_id: String,
    /// Role of the entity within its service, e.g. `temperature`.
    pub role: String,
    pub platform: Platform,
    pub use_device_name: bool,
    pub name: Option<String>,
    pub translation_key: Option<String>,
    pub device_class: Option<String>,
    pub state_class: Option<StateClass>,
    pub unit: Option<String>,
    pub entity_category: Option<EntityCategory>,
    pub enabled_by_default: bool,
    /// Only set when the entity has no device class.
    pub icon: Option<String>,
    /// Decimals Home Assistant shows. Counts carry `Some(0)` and integral numbers; consumers
    /// publishing text should write integral numbers without decimals (`3`, not `3.0`).
    pub suggested_display_precision: Option<u8>,
    /// Options of enum sensors and selects (lowercase snake keys).
    pub options: Vec<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    /// Keys of the [`ServiceStates`](crate::ServiceStates) the value is computed from.
    pub sources: Vec<String>,
    pub features: Features,
    /// The entity has extra state attributes, see [`attributes`](crate::attributes).
    #[serde(default)]
    pub has_attributes: bool,
    /// Suggested English object id (entity id without domain), see
    /// [`object_id`](crate::object_id). The mapping knows no device names and leaves it
    /// `None`; consumers that know the device fill it in (`bshb-hub` snapshots).
    #[serde(default)]
    pub object_id: Option<String>,
}

/// Current Home Assistant value of an entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum HaValue {
    /// State not (yet) known or not representable.
    Unknown,
    /// `on`/`off` of binary sensors and switches.
    Bool(bool),
    Number(f64),
    /// Enum option key, select option or ISO 8601 timestamp.
    Text(String),
    Climate(ClimateValue),
    Alarm(AlarmState),
    Cover(CoverValue),
    Light(LightValue),
    /// Latest event; `id` changes with every new event (e.g. its timestamp).
    Event(EventValue),
    /// Software update entity.
    Update(UpdateValue),
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ClimateValue {
    pub current_temperature: Option<f64>,
    pub target_temperature: Option<f64>,
    pub hvac_mode: Option<HvacMode>,
    pub hvac_action: Option<HvacAction>,
    pub preset_mode: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CoverValue {
    /// 0 = closed, 100 = open.
    pub position: Option<u8>,
    pub state: Option<CoverState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LightValue {
    pub on: Option<bool>,
    /// 0..=255
    pub brightness: Option<u8>,
    /// The SHC does not report which color mode is active: lights with RGB report
    /// [`ColorMode::Rgb`], others their only mode. Consumers may track the last command instead.
    pub color_mode: Option<ColorMode>,
    pub color_temp_kelvin: Option<u32>,
    pub rgb: Option<[u8; 3]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventValue {
    pub event_type: String,
    pub id: String,
}

/// State of an update entity.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UpdateValue {
    pub installed_version: Option<String>,
    /// Equals `installed_version` when no update is available.
    pub latest_version: Option<String>,
    pub in_progress: bool,
}

/// Parameters of a light `turn_on`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LightOn {
    /// 0..=255
    pub brightness: Option<u8>,
    pub color_temp_kelvin: Option<u32>,
    pub rgb: Option<[u8; 3]>,
}

/// A Home Assistant service call on an entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", content = "value", rename_all = "snake_case")]
pub enum HaCommand {
    TurnOn,
    TurnOff,
    Press,
    SetValue(f64),
    SelectOption(String),
    SetTemperature(f64),
    SetHvacMode(HvacMode),
    SetPresetMode(String),
    ArmHome,
    ArmAway,
    ArmCustomBypass,
    Disarm,
    OpenCover,
    CloseCover,
    StopCover,
    /// 0 = closed, 100 = open.
    SetCoverPosition(u8),
    LightOn(LightOn),
    /// Install the available software update (update entities).
    Install,
    /// Climate entities: hold `temperature` until `until` (RFC 3339 timestamp with offset, e.g.
    /// `2026-12-21T18:00:00+01:00`), then return to the schedule. The consumer computes `until`
    /// from the requested duration: this crate has no clock or time zone.
    SetTemporaryTemperature {
        temperature: f64,
        until: String,
    },
}

/// HTTP method of a [`Command`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    Post,
    Put,
    Delete,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
        }
    }
}

/// A request to send to the SHC to execute an [`HaCommand`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Command {
    /// `PUT /devices/{device}/services/{service}/state` with `patch` (contains `@type`).
    PutState {
        device_id: String,
        service_id: String,
        patch: Value,
    },
    /// `POST /devices/{device}/services/{service}/operation/{operation}`.
    Operation {
        device_id: String,
        service_id: String,
        operation: String,
        body: Option<Value>,
    },
    /// Any other request, path relative to the API root (`/smarthome`).
    Rest {
        method: Method,
        path: String,
        body: Option<Value>,
    },
}

impl Command {
    pub fn method(&self) -> Method {
        match self {
            Self::PutState { .. } => Method::Put,
            Self::Operation { .. } => Method::Post,
            Self::Rest { method, .. } => *method,
        }
    }

    /// Request path relative to the API root, with id segments percent-encoded.
    pub fn path(&self) -> String {
        match self {
            Self::PutState {
                device_id,
                service_id,
                ..
            } => format!(
                "/devices/{}/services/{}/state",
                encode_segment(device_id),
                encode_segment(service_id)
            ),
            Self::Operation {
                device_id,
                service_id,
                operation,
                ..
            } => format!(
                "/devices/{}/services/{}/operation/{}",
                encode_segment(device_id),
                encode_segment(service_id),
                encode_segment(operation)
            ),
            Self::Rest { path, .. } => path.clone(),
        }
    }

    pub fn body(&self) -> Option<&Value> {
        match self {
            Self::PutState { patch, .. } => Some(patch),
            Self::Operation { body, .. } | Self::Rest { body, .. } => body.as_ref(),
        }
    }
}

/// Percent-encodes a path segment. Keeps unreserved characters and `:` (used in device ids).
pub(crate) fn encode_segment(segment: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b':') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Error of [`command`](crate::command).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CommandError {
    #[error("{platform:?} entity {unique_id} does not support {command}")]
    Unsupported {
        unique_id: String,
        platform: Platform,
        command: String,
    },
    #[error("field {field} of service {service} is not writable")]
    NotWritable { service: String, field: String },
    #[error("operation {operation} of service {service} is not available")]
    NoOperation { service: String, operation: String },
    #[error("invalid option {0}")]
    InvalidOption(String),
    #[error("value {value} is outside {min}..={max}")]
    OutOfRange { value: f64, min: f64, max: f64 },
    /// The command rewrites a controller resource whose current document is needed; use
    /// [`SystemStates::command`](crate::SystemStates::command).
    #[error("entity {unique_id} needs the current system state for this command")]
    StateUnavailable { unique_id: String },
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn put_state_path_encodes_ids() {
        let cmd = Command::PutState {
            device_id: "hdm:HomeMaticIP:000000000000000000000001#2".into(),
            service_id: "PowerSwitch".into(),
            patch: json!({"@type": "powerSwitchState", "switchState": "ON"}),
        };
        assert_eq!(cmd.method(), Method::Put);
        assert_eq!(
            cmd.path(),
            "/devices/hdm:HomeMaticIP:000000000000000000000001%232/services/PowerSwitch/state"
        );
        assert_eq!(
            cmd.body(),
            Some(&json!({"@type": "powerSwitchState", "switchState": "ON"}))
        );
    }

    #[test]
    fn operation_and_rest_paths() {
        let op = Command::Operation {
            device_id: "hdm:ZigBee:1".into(),
            service_id: "PowerMeter".into(),
            operation: "resetEnergySummation".into(),
            body: None,
        };
        assert_eq!(op.method(), Method::Post);
        assert_eq!(
            op.path(),
            "/devices/hdm:ZigBee:1/services/PowerMeter/operation/resetEnergySummation"
        );
        assert_eq!(op.body(), None);
        let rest = Command::Rest {
            method: Method::Post,
            path: "/intrusion/actions/disarm".into(),
            body: None,
        };
        assert_eq!(rest.path(), "/intrusion/actions/disarm");
        assert_eq!(rest.method().as_str(), "POST");
    }

    #[test]
    fn values_serialize_tagged() {
        let v = serde_json::to_value(HaValue::Number(21.5)).expect("serializes");
        assert_eq!(v, json!({"type": "number", "value": 21.5}));
        let v = serde_json::to_value(Platform::BinarySensor).expect("serializes");
        assert_eq!(v, json!("binary_sensor"));
        assert_eq!(Platform::AlarmControlPanel.as_str(), "alarm_control_panel");
    }
}
