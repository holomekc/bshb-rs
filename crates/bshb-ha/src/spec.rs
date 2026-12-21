//! Table of simple entities: one SHC service field → one Home Assistant entity.
//!
//! Only HA modelling lives here (platform, device class, unit, category, …). API facts such as
//! enum values, writability and state `@type`s come from the schema at runtime.

use crate::model::{EntityCategory, Platform, StateClass};

/// Bound of a number entity, read from a state field (with fallback).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Bound {
    Field(&'static str, f64),
}

/// How an entity reads (and writes) its service state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    /// Numeric sensor.
    Measure(&'static str),
    /// Enum sensor; options from the schema.
    Enum(&'static str),
    /// Timestamp sensor (ISO 8601 string field).
    Timestamp(&'static str),
    /// Binary sensor, on when the enum field has one of the values.
    OneOf(&'static str, &'static [&'static str]),
    /// Binary sensor from a boolean field.
    Flag(&'static str),
    /// Binary sensor, on for `hold_ms` after the ISO 8601 timestamp in the field (the controller
    /// only reports when something happened, not whether it is still going on).
    Recent { field: &'static str, hold_ms: u64 },
    /// Binary sensor, on when `faults.entries[].type` contains one of the types (any if empty).
    /// A service without state has no faults.
    Fault(&'static [&'static str]),
    /// Switch over an enum field.
    SwitchEnum {
        field: &'static str,
        on: &'static str,
        off: &'static str,
    },
    /// Switch over a boolean field.
    SwitchFlag(&'static str),
    Number {
        field: &'static str,
        min: Bound,
        max: Bound,
        step: Bound,
    },
    /// Select over an enum field; `supported` names a state array that narrows the options.
    Select {
        field: &'static str,
        supported: Option<&'static str>,
    },
    /// Button writing a fixed enum value.
    PutButton {
        field: &'static str,
        value: &'static str,
    },
    /// Button calling a service operation.
    OperationButton(&'static str),
    /// Button posting to an API path.
    RestButton(&'static str),
}

impl Kind {
    pub(crate) fn platform(self) -> Platform {
        match self {
            Self::Measure(_) | Self::Enum(_) | Self::Timestamp(_) => Platform::Sensor,
            Self::OneOf(..) | Self::Flag(_) | Self::Recent { .. } | Self::Fault(_) => {
                Platform::BinarySensor
            }
            Self::SwitchEnum { .. } | Self::SwitchFlag(_) => Platform::Switch,
            Self::Number { .. } => Platform::Number,
            Self::Select { .. } => Platform::Select,
            Self::PutButton { .. } | Self::OperationButton(_) | Self::RestButton(_) => {
                Platform::Button
            }
        }
    }

    /// The state field the entity reads or writes, if any.
    #[cfg(test)]
    pub(crate) fn field(self) -> Option<&'static str> {
        match self {
            Self::Measure(f)
            | Self::Enum(f)
            | Self::Timestamp(f)
            | Self::OneOf(f, _)
            | Self::Flag(f)
            | Self::Recent { field: f, .. }
            | Self::SwitchFlag(f)
            | Self::SwitchEnum { field: f, .. }
            | Self::Number { field: f, .. }
            | Self::Select { field: f, .. }
            | Self::PutButton { field: f, .. } => Some(f),
            Self::Fault(_) => Some("faults"),
            Self::OperationButton(_) | Self::RestButton(_) => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn writes(self) -> bool {
        matches!(
            self,
            Self::SwitchEnum { .. }
                | Self::SwitchFlag(_)
                | Self::Number { .. }
                | Self::Select { .. }
                | Self::PutButton { .. }
        )
    }
}

/// Condition for creating an entity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum When {
    Always,
    /// The service state contains the field.
    HasField(&'static str),
    /// The device does not have the service (avoids duplicates).
    LacksService(&'static str),
    Models(&'static [&'static str]),
    NotModels(&'static [&'static str]),
    Profiles(&'static [&'static str]),
    NotProfiles(&'static [&'static str]),
    /// The service offers the operation (schema or live service document).
    Operation(&'static str),
}

/// One row of the table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spec {
    pub(crate) service: &'static str,
    pub(crate) role: &'static str,
    pub(crate) kind: Kind,
    pub(crate) translation_key: Option<&'static str>,
    pub(crate) device_name: bool,
    pub(crate) device_class: Option<&'static str>,
    pub(crate) state_class: Option<StateClass>,
    pub(crate) unit: Option<&'static str>,
    pub(crate) category: Option<EntityCategory>,
    pub(crate) enabled: bool,
    pub(crate) icon: Option<&'static str>,
    pub(crate) precision: Option<u8>,
    pub(crate) when: When,
}

/// A row with the role as translation key and no other attributes.
const fn spec(service: &'static str, role: &'static str, kind: Kind) -> Spec {
    Spec {
        service,
        role,
        kind,
        translation_key: Some(role),
        device_name: false,
        device_class: None,
        state_class: None,
        unit: None,
        category: None,
        enabled: true,
        icon: None,
        precision: None,
        when: When::Always,
    }
}

impl Spec {
    /// Device class, keeping the translated name.
    const fn class(mut self, class: &'static str) -> Self {
        self.device_class = Some(class);
        self
    }
    /// Device class that also provides the name.
    const fn class_name(mut self, class: &'static str) -> Self {
        self.device_class = Some(class);
        self.translation_key = None;
        self
    }
    /// Main feature of the device: named after the device.
    const fn main(mut self) -> Self {
        self.device_name = true;
        self.translation_key = None;
        self
    }
    const fn measurement(mut self) -> Self {
        self.state_class = Some(StateClass::Measurement);
        self
    }
    const fn total_increasing(mut self) -> Self {
        self.state_class = Some(StateClass::TotalIncreasing);
        self
    }
    const fn unit(mut self, unit: &'static str) -> Self {
        self.unit = Some(unit);
        self
    }
    const fn config(mut self) -> Self {
        self.category = Some(EntityCategory::Config);
        self
    }
    const fn diagnostic(mut self) -> Self {
        self.category = Some(EntityCategory::Diagnostic);
        self
    }
    const fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
    const fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }
    const fn precision(mut self, digits: u8) -> Self {
        self.precision = Some(digits);
        self
    }
    const fn when(mut self, when: When) -> Self {
        self.when = when;
        self
    }
}

const CELSIUS: &str = "°C";
const PERCENT: &str = "%";

/// Plugs: their switch is an outlet.
pub(crate) const OUTLET_MODELS: &[&str] = &["PLUG_COMPACT", "PLUG_COMPACT_DUAL", "PSM", "BSM"];
/// Devices whose switching service is exposed as a light (see `light.rs`).
pub(crate) const LIGHT_MODELS: &[&str] = &[
    "HUE_LIGHT",
    "LEDVANCE_LIGHT",
    "MICROMODULE_DIMMER",
    "MICROMODULE_LIGHT_ATTACHED",
    "MICROMODULE_LIGHT_CONTROL",
];
const NOT_SWITCH_MODELS: &[&str] = &[
    "PLUG_COMPACT",
    "PLUG_COMPACT_DUAL",
    "PSM",
    "BSM",
    "HUE_LIGHT",
    "LEDVANCE_LIGHT",
    "MICROMODULE_DIMMER",
    "MICROMODULE_LIGHT_ATTACHED",
    "MICROMODULE_LIGHT_CONTROL",
];
const DOOR_PROFILES: &[&str] = &["ENTRANCE_DOOR", "FRENCH_WINDOW"];
const LOW_BATTERY: &[&str] = &["LOW_BATTERY", "CRITICALLY_LOW_BATTERY"];
const ANY_FAULT: &[&str] = &[];
/// Motion detectors report motion only as it happens: shown as motion for this long.
const MOTION_HOLD_MS: u64 = 3 * 60 * 1000;

pub(crate) static SPECS: &[Spec] = &[
    // --- climate sensors and thermostat settings
    spec(
        "TemperatureLevel",
        "temperature",
        Kind::Measure("temperature"),
    )
    .class_name("temperature")
    .measurement()
    .unit(CELSIUS)
    .precision(1),
    spec("HumidityLevel", "humidity", Kind::Measure("humidity"))
        .class_name("humidity")
        .measurement()
        .unit(PERCENT)
        .precision(0),
    spec("ValveTappet", "valve_position", Kind::Measure("position"))
        .measurement()
        .unit(PERCENT)
        .icon("mdi:pipe-valve"),
    spec("ValveTappet", "valve_status", Kind::Enum("value"))
        .diagnostic()
        .icon("mdi:pipe-valve"),
    spec(
        "Thermostat",
        "child_lock",
        Kind::SwitchEnum {
            field: "childLock",
            on: "ON",
            off: "OFF",
        },
    )
    .config()
    .icon("mdi:lock"),
    spec(
        "TemperatureOffset",
        "temperature_offset",
        Kind::Number {
            field: "offset",
            min: Bound::Field("minOffset", -5.0),
            max: Bound::Field("maxOffset", 5.0),
            step: Bound::Field("stepSize", 0.1),
        },
    )
    .config()
    .unit(CELSIUS)
    .icon("mdi:thermometer-chevron-up"),
    spec(
        "DisplayConfiguration",
        "display_brightness",
        Kind::Number {
            field: "displayBrightness",
            min: Bound::Field("displayBrightnessMin", 10.0),
            max: Bound::Field("displayBrightnessMax", 100.0),
            step: Bound::Field("displayBrightnessStepSize", 10.0),
        },
    )
    .config()
    .unit(PERCENT)
    .icon("mdi:brightness-6"),
    spec(
        "DisplayConfiguration",
        "display_on_time",
        Kind::Number {
            field: "displayOnTime",
            min: Bound::Field("displayOnTimeMin", 5.0),
            max: Bound::Field("displayOnTimeMax", 30.0),
            step: Bound::Field("displayOnTimeStepSize", 5.0),
        },
    )
    .config()
    .class("duration")
    .unit("s"),
    spec(
        "DisplayConfiguration",
        "humidity_warning",
        Kind::SwitchFlag("humidityWarningEnabled"),
    )
    .config()
    .icon("mdi:water-alert")
    .when(When::HasField("humidityWarningEnabled")),
    spec(
        "DisplayDirection",
        "display_direction",
        Kind::Select {
            field: "direction",
            supported: None,
        },
    )
    .config()
    .icon("mdi:screen-rotation"),
    spec(
        "DisplayedTemperatureConfiguration",
        "displayed_temperature",
        Kind::Select {
            field: "displayedTemperature",
            supported: None,
        },
    )
    .config()
    .icon("mdi:thermometer"),
    spec(
        "SilentMode",
        "silent_mode",
        Kind::SwitchEnum {
            field: "mode",
            on: "MODE_SILENT",
            off: "MODE_NORMAL",
        },
    )
    .config()
    .icon("mdi:volume-off"),
    spec(
        "WallThermostatConfiguration",
        "heater_type",
        Kind::Select {
            field: "heaterType",
            supported: Some("supportedHeaterTypes"),
        },
    )
    .config()
    .icon("mdi:radiator"),
    spec(
        "WallThermostatConfiguration",
        "valve_type",
        Kind::Select {
            field: "valveType",
            supported: None,
        },
    )
    .config()
    .icon("mdi:pipe-valve"),
    spec(
        "WallThermostatConfiguration",
        "decalcification_protection",
        Kind::SwitchFlag("decalcificationProtectionEnabled"),
    )
    .config()
    .icon("mdi:shield-sync"),
    spec(
        "TerminalConfiguration",
        "terminal_type",
        Kind::Select {
            field: "type",
            supported: Some("supportedTypes"),
        },
    )
    .config()
    .icon("mdi:connection"),
    spec(
        "TerminalConfiguration",
        "floor_temperature",
        Kind::Measure("temperature"),
    )
    .class("temperature")
    .measurement()
    .unit(CELSIUS)
    .precision(1)
    .when(When::HasField("temperature")),
    spec(
        "RoomClimateControl",
        "summer_mode",
        Kind::SwitchFlag("summerMode"),
    )
    .config()
    .icon("mdi:weather-sunny"),
    spec(
        "RoomClimateControl",
        "ventilation",
        Kind::Flag("ventilationMode"),
    )
    .class("window"),
    spec("RoomClimateControl", "heat_demand", Kind::Flag("hasDemand")).icon("mdi:fire"),
    // --- door/window contacts and alarm system
    spec("ShutterContact", "contact", Kind::OneOf("value", &["OPEN"]))
        .main()
        .class("door")
        .when(When::Profiles(DOOR_PROFILES)),
    spec("ShutterContact", "contact", Kind::OneOf("value", &["OPEN"]))
        .main()
        .class("window")
        .when(When::NotProfiles(DOOR_PROFILES)),
    spec(
        "Bypass",
        "bypass",
        Kind::SwitchEnum {
            field: "state",
            on: "BYPASS_ACTIVE",
            off: "BYPASS_INACTIVE",
        },
    )
    .icon("mdi:shield-off-outline"),
    spec(
        "VibrationSensor",
        "vibration",
        Kind::OneOf("value", &["VIBRATION_DETECTED"]),
    )
    .class_name("vibration"),
    spec(
        "VibrationSensor",
        "vibration_detection",
        Kind::SwitchFlag("enabled"),
    )
    .config()
    .icon("mdi:vibrate"),
    spec(
        "VibrationSensor",
        "vibration_sensitivity",
        Kind::Select {
            field: "sensitivity",
            supported: None,
        },
    )
    .config()
    .icon("mdi:tune-variant"),
    spec("SurveillanceAlarm", "alarm_state", Kind::Enum("value")).icon("mdi:alarm-light"),
    // smoke of any detector (Twinguards have no alarm service of their own); muted = still on
    spec(
        "SurveillanceAlarm",
        "smoke",
        Kind::OneOf("value", &["ALARM_ON", "ALARM_MUTED"]),
    )
    .main()
    .class("smoke")
    .when(When::Models(&["SMOKE_DETECTION_SYSTEM"])),
    spec(
        "IntrusionDetectionControl",
        "mute",
        Kind::RestButton("/intrusion/actions/mute"),
    )
    .icon("mdi:volume-off"),
    spec(
        "SmokeDetectionControl",
        "mute",
        Kind::PutButton {
            field: "value",
            value: "REQUEST_MUTE_SECONDARY_ALARMS",
        },
    )
    .icon("mdi:volume-off"),
    // --- device health
    spec("BatteryLevel", "battery", Kind::Fault(LOW_BATTERY))
        .class_name("battery")
        .diagnostic(),
    spec("DeviceDefect", "defect", Kind::Fault(ANY_FAULT))
        .class_name("problem")
        .diagnostic(),
    spec(
        "CommunicationQuality",
        "communication_quality",
        Kind::Enum("quality"),
    )
    .diagnostic()
    .disabled()
    .icon("mdi:signal"),
    spec(
        "ChildProtection",
        "child_lock",
        Kind::Flag("childLockActive"),
    )
    .diagnostic()
    .icon("mdi:lock"),
    spec(
        "Routing",
        "routing",
        Kind::SwitchEnum {
            field: "value",
            on: "ENABLED",
            off: "DISABLED",
        },
    )
    .config()
    .disabled()
    .icon("mdi:router-network"),
    // --- switches and metering
    spec(
        "PowerSwitch",
        "switch",
        Kind::SwitchEnum {
            field: "switchState",
            on: "ON",
            off: "OFF",
        },
    )
    .main()
    .class("outlet")
    .when(When::Models(OUTLET_MODELS)),
    spec(
        "PowerSwitch",
        "switch",
        Kind::SwitchEnum {
            field: "switchState",
            on: "ON",
            off: "OFF",
        },
    )
    .main()
    .class("switch")
    .when(When::NotModels(NOT_SWITCH_MODELS)),
    spec("PowerMeter", "power", Kind::Measure("powerConsumption"))
        .class_name("power")
        .measurement()
        .unit("W")
        .precision(1),
    spec("PowerMeter", "energy", Kind::Measure("energyConsumption"))
        .class_name("energy")
        .total_increasing()
        .unit("Wh")
        .precision(0),
    spec("PowerMeter", "energy_yield", Kind::Measure("energyYield"))
        .class("energy")
        .total_increasing()
        .unit("Wh")
        .precision(0)
        .when(When::HasField("energyYield")),
    spec(
        "PowerMeter",
        "reset_energy",
        Kind::OperationButton("resetEnergySummation"),
    )
    .config()
    .disabled()
    .icon("mdi:counter")
    .when(When::Operation("resetEnergySummation")),
    spec(
        "PowerSwitchProgram",
        "switch_program",
        Kind::Select {
            field: "operationMode",
            supported: None,
        },
    )
    .config()
    .icon("mdi:calendar-clock"),
    spec(
        "PowerSwitchConfiguration",
        "state_after_power_outage",
        Kind::Select {
            field: "stateAfterPowerOutage",
            supported: Some("supportedStatesAfterPowerOutage"),
        },
    )
    .config()
    .icon("mdi:power-plug-outline"),
    spec(
        "EnergySavingMode",
        "energy_saving_mode",
        Kind::SwitchFlag("energySavingModeEnabled"),
    )
    .config()
    .icon("mdi:leaf"),
    spec(
        "LedBrightnessConfiguration",
        "led_brightness",
        Kind::Number {
            field: "brightness",
            min: Bound::Field("minBrightness", 0.0),
            max: Bound::Field("maxBrightness", 100.0),
            step: Bound::Field("stepSize", 1.0),
        },
    )
    .config()
    .unit(PERCENT)
    .icon("mdi:led-on"),
    // --- air quality and smoke
    spec(
        "AirQualityLevel",
        "temperature",
        Kind::Measure("temperature"),
    )
    .class_name("temperature")
    .measurement()
    .unit(CELSIUS)
    .precision(1)
    .when(When::LacksService("TemperatureLevel")),
    spec("AirQualityLevel", "humidity", Kind::Measure("humidity"))
        .class_name("humidity")
        .measurement()
        .unit(PERCENT)
        .precision(0)
        .when(When::LacksService("HumidityLevel")),
    spec("AirQualityLevel", "purity", Kind::Measure("purity"))
        .class_name("carbon_dioxide")
        .measurement()
        .unit("ppm")
        .precision(0),
    spec(
        "AirQualityLevel",
        "air_quality",
        Kind::Enum("combinedRating"),
    )
    .icon("mdi:air-filter"),
    spec(
        "AirQualityLevel",
        "air_quality_description",
        Kind::Enum("description"),
    )
    .icon("mdi:air-filter"),
    spec(
        "AirQualityLevel",
        "temperature_rating",
        Kind::Enum("temperatureRating"),
    )
    .icon("mdi:thermometer-check"),
    spec(
        "AirQualityLevel",
        "humidity_rating",
        Kind::Enum("humidityRating"),
    )
    .icon("mdi:water-check"),
    spec(
        "AirQualityLevel",
        "purity_rating",
        Kind::Enum("purityRating"),
    )
    .icon("mdi:molecule-co2"),
    spec("SmokeDetectorCheck", "smoke_test", Kind::Enum("value"))
        .diagnostic()
        .icon("mdi:smoke-detector-variant"),
    spec(
        "SmokeSensitivity",
        "smoke_sensitivity",
        Kind::Select {
            field: "smokeSensitivity",
            supported: None,
        },
    )
    .config()
    .icon("mdi:smoke-detector-variant"),
    spec(
        "SmokeSensitivity",
        "pre_alarm",
        Kind::SwitchFlag("preAlarmEnabled"),
    )
    .config()
    .icon("mdi:alarm-light-outline"),
    spec(
        "TwinguardNightlyPromise",
        "nightly_promise",
        Kind::SwitchFlag("nightlyPromiseEnabled"),
    )
    .config()
    .icon("mdi:weather-night"),
    spec("Alarm", "smoke", Kind::OneOf("value", &["PRIMARY_ALARM"]))
        .main()
        .class("smoke"),
    spec("Alarm", "smoke_alarm_state", Kind::Enum("value")).icon("mdi:alarm-light"),
    // --- motion detectors
    spec(
        "LatestMotion",
        "motion_detected",
        Kind::Recent {
            field: "latestMotionDetected",
            hold_ms: MOTION_HOLD_MS,
        },
    )
    .main()
    .class("motion"),
    spec(
        "LatestMotion",
        "last_motion",
        Kind::Timestamp("latestMotionDetected"),
    )
    .class("timestamp"),
    spec(
        "MultiLevelSensor",
        "illuminance",
        Kind::Measure("illuminance"),
    )
    .class_name("illuminance")
    .measurement()
    .unit("lx")
    .precision(0),
    spec("OccupancyDetection", "occupancy", Kind::Flag("isOccupied")).class_name("occupancy"),
    spec("LatestTamper", "tamper", Kind::Flag("wasTampered"))
        .class_name("tamper")
        .diagnostic(),
    spec(
        "LatestTamper",
        "tamper_protection",
        Kind::SwitchFlag("tamperProtectionEnabled"),
    )
    .config()
    .icon("mdi:shield-alert-outline"),
    spec(
        "PirSensorConfiguration",
        "motion_sensitivity",
        Kind::Select {
            field: "motionSensitivity",
            supported: None,
        },
    )
    .config()
    .icon("mdi:tune-variant"),
    spec("PetImmunity", "pet_immunity", Kind::SwitchFlag("enabled"))
        .config()
        .icon("mdi:paw"),
    // --- water leakage
    spec(
        "WaterLeakageSensor",
        "leakage",
        Kind::OneOf("state", &["LEAKAGE_DETECTED"]),
    )
    .main()
    .class("moisture"),
    spec("WaterLeakageSensor", "mute", Kind::OperationButton("mute"))
        .icon("mdi:volume-off")
        .when(When::Operation("mute")),
    spec(
        "WaterLeakageSensorCheck",
        "leakage_test",
        Kind::Enum("result"),
    )
    .diagnostic()
    .icon("mdi:water-check"),
    spec(
        "WaterLeakageSensorCheck",
        "start_leakage_test",
        Kind::OperationButton("triggerCheck"),
    )
    .diagnostic()
    .icon("mdi:water-check")
    .when(When::Operation("triggerCheck")),
    spec(
        "WaterLeakageSensorTilt",
        "acoustic_signal",
        Kind::SwitchEnum {
            field: "acousticSignalState",
            on: "ENABLED",
            off: "DISABLED",
        },
    )
    .config()
    .icon("mdi:volume-high"),
    spec(
        "WaterLeakageSensorTilt",
        "push_notifications",
        Kind::SwitchEnum {
            field: "pushNotificationState",
            on: "ENABLED",
            off: "DISABLED",
        },
    )
    .config()
    .icon("mdi:bell"),
    // --- cameras
    spec(
        "PrivacyMode",
        "privacy_mode",
        Kind::OneOf("value", &["ENABLED"]),
    )
    .icon("mdi:eye-off"),
    spec(
        "CameraNotification",
        "camera_notifications",
        Kind::SwitchEnum {
            field: "value",
            on: "ENABLED",
            off: "DISABLED",
        },
    )
    .config()
    .icon("mdi:bell"),
    spec(
        "CameraLight",
        "camera_light",
        Kind::SwitchEnum {
            field: "value",
            on: "ON",
            off: "OFF",
        },
    )
    .icon("mdi:lightbulb"),
    // --- system services
    spec(
        "PresenceSimulationConfiguration",
        "presence_simulation",
        Kind::SwitchFlag("enabled"),
    )
    .icon("mdi:home-clock"),
    spec(
        "VentilationDelay",
        "ventilation_delay",
        Kind::Measure("delay"),
    )
    .diagnostic()
    .icon("mdi:timer-outline"),
    spec(
        "OutdoorSirenPowerSupply",
        "battery_level",
        Kind::Measure("batteryPercentageRemaining"),
    )
    .class_name("battery")
    .measurement()
    .unit(PERCENT)
    .diagnostic(),
];

/// The row of `service_id`/`role` that applies to an existing entity. Rows sharing a role
/// differ only in conditions and attributes, not in reading or writing.
pub(crate) fn find(service_id: &str, role: &str) -> Option<&'static Spec> {
    SPECS
        .iter()
        .find(|s| s.service == service_id && s.role == role)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::schema;

    #[test]
    fn every_field_exists_in_the_schema() {
        for spec in SPECS {
            assert!(
                schema::service(spec.service).is_some(),
                "unknown service {}",
                spec.service
            );
            if let Some(field) = spec.kind.field() {
                assert!(
                    schema::field(spec.service, field).is_some(),
                    "{}.{field} is not in the schema",
                    spec.service
                );
            }
        }
    }

    #[test]
    fn writers_only_use_writable_fields() {
        for spec in SPECS.iter().filter(|s| s.kind.writes()) {
            let field = spec.kind.field().unwrap_or_default();
            assert!(
                schema::is_writable(spec.service, field),
                "{}.{field} is not writable",
                spec.service
            );
        }
    }

    #[test]
    fn enum_values_used_by_the_table_exist() {
        for spec in SPECS {
            let field = spec.kind.field().unwrap_or_default();
            let values: Vec<&str> = match spec.kind {
                Kind::OneOf(_, on) => on.to_vec(),
                Kind::SwitchEnum { on, off, .. } => vec![on, off],
                Kind::PutButton { value, .. } => vec![value],
                Kind::Fault(types) => types.to_vec(),
                _ => vec![],
            };
            let known = schema::enum_values(spec.service, field);
            for value in values {
                assert!(
                    known.iter().any(|k| k == value),
                    "{}.{field} has no value {value}",
                    spec.service
                );
            }
            if matches!(spec.kind, Kind::Enum(_) | Kind::Select { .. }) {
                assert!(!known.is_empty(), "{}.{field} is no enum", spec.service);
            }
        }
    }

    #[test]
    fn rest_buttons_use_known_endpoints() {
        for spec in SPECS {
            if let Kind::RestButton(path) = spec.kind {
                assert!(schema::has_endpoint("POST", path), "{path}");
            }
        }
    }

    #[test]
    fn rows_sharing_a_role_read_the_same_way() {
        for a in SPECS {
            let b = find(a.service, a.role).expect("found");
            assert_eq!(a.kind, b.kind, "{}/{}", a.service, a.role);
            assert_eq!(a.translation_key, b.translation_key);
        }
        let distinct: BTreeSet<_> = SPECS.iter().map(|s| (s.service, s.role)).collect();
        assert!(distinct.len() > 60);
    }

    #[test]
    fn icons_only_without_device_class_and_enum_sensors_without_units() {
        for spec in SPECS {
            assert!(
                spec.icon.is_none() || spec.device_class.is_none(),
                "{}/{}",
                spec.service,
                spec.role
            );
            if matches!(spec.kind, Kind::Enum(_)) {
                assert!(spec.unit.is_none() && spec.state_class.is_none());
            }
            assert!(
                spec.device_name || spec.translation_key.is_some() || spec.device_class.is_some(),
                "{}/{} has no name",
                spec.service,
                spec.role
            );
        }
    }
}
