//! The mapping applied to a complete (sanitized) installation.

use std::collections::BTreeSet;

use bshb_ha::{
    AlarmState, ClimateValue, EntityCategory, EntityDescription, Features, HaValue, HvacAction,
    HvacMode, Platform, ServiceStates, StateClass, entities, ha_device, value,
};
use serde_json::Value;

struct Installation {
    devices: Vec<Value>,
    services: Vec<Value>,
    rooms: Vec<Value>,
}

impl Installation {
    fn load() -> Self {
        let json: Value =
            serde_json::from_str(include_str!("fixtures/installation.json")).unwrap_or(Value::Null);
        let list = |key: &str| json[key].as_array().cloned().unwrap_or_default();
        Self {
            devices: list("devices"),
            services: list("services"),
            rooms: list("rooms"),
        }
    }

    fn device(&self, id: &str) -> &Value {
        self.devices
            .iter()
            .find(|d| d["id"] == id)
            .unwrap_or(&Value::Null)
    }

    fn entities(&self, id: &str) -> Vec<EntityDescription> {
        entities(self.device(id), &self.services)
    }

    fn entity(&self, id: &str, role: &str) -> Option<EntityDescription> {
        self.entities(id).into_iter().find(|e| e.role == role)
    }

    fn value(&self, id: &str, role: &str) -> Option<HaValue> {
        let entity = self.entity(id, role)?;
        Some(value(
            &entity,
            &ServiceStates::for_device(id, &self.services),
        ))
    }
}

const WINDOW: &str = "hdm:ZigBee:0000000000000001";
const TRV: &str = "hdm:ZigBee:0000000000000002";
const PLUG: &str = "hdm:ZigBee:0000000000000005";
const CAMERA: &str = "hdm:Cameras:00000000-0000-0000-0000-000000000006";
const DOOR: &str = "hdm:ZigBee:0000000000000008";
const WALL: &str = "hdm:ZigBee:0000000000000009";
const TWINGUARD: &str = "hdm:ZigBee:000000000000000a";
const MOTION: &str = "hdm:ZigBee:000000000000000e";
const HUE_MANAGER: &str = "hdm:PhilipsHueBridge:PhilipsHueBridgeManager";

#[expect(clippy::unnecessary_wraps, reason = "compared against Option values")]
fn text(s: &str) -> Option<HaValue> {
    Some(HaValue::Text(s.to_owned()))
}

#[test]
fn every_device_maps_with_unique_stable_ids() {
    let inst = Installation::load();
    assert_eq!(inst.devices.len(), 23);
    let mut ids = BTreeSet::new();
    for device in &inst.devices {
        let id = device["id"].as_str().unwrap_or_default();
        let first = inst.entities(id);
        assert_eq!(first, inst.entities(id), "deterministic for {id}");
        let states = ServiceStates::for_device(id, &inst.services);
        for e in first {
            assert!(ids.insert(e.unique_id.clone()), "duplicate {}", e.unique_id);
            let _ = value(&e, &states);
        }
        assert!(ha_device(device, &inst.rooms).is_some());
    }
    assert!(ids.len() > 100, "{}", ids.len());
}

#[test]
fn devices_without_known_services_have_no_entities() {
    let inst = Installation::load();
    assert!(inst.entities(CAMERA).is_empty());
    assert!(inst.entities(HUE_MANAGER).is_empty());
}

#[test]
fn window_contact() {
    let inst = Installation::load();
    let roles: Vec<String> = inst.entities(WINDOW).into_iter().map(|e| e.role).collect();
    assert_eq!(
        roles,
        ["communication_quality", "contact", "battery", "bypass"]
    );
    let contact = inst.entity(WINDOW, "contact").expect("contact");
    assert_eq!(
        contact.unique_id,
        "hdm:ZigBee:0000000000000001_ShutterContact_contact"
    );
    assert_eq!(contact.platform, Platform::BinarySensor);
    assert_eq!(contact.device_class.as_deref(), Some("window"));
    assert!(contact.use_device_name);
    assert_eq!(inst.value(WINDOW, "contact"), Some(HaValue::Bool(false)));
    // BatteryLevel without state: no faults
    assert_eq!(inst.value(WINDOW, "battery"), Some(HaValue::Bool(false)));
    assert_eq!(inst.value(WINDOW, "bypass"), Some(HaValue::Bool(false)));
    // "UNKNOWN" is not a schema value
    assert_eq!(
        inst.value(WINDOW, "communication_quality"),
        Some(HaValue::Unknown)
    );
    let quality = inst
        .entity(WINDOW, "communication_quality")
        .expect("quality");
    assert_eq!(quality.entity_category, Some(EntityCategory::Diagnostic));
    assert!(!quality.enabled_by_default);
    assert_eq!(quality.device_class.as_deref(), Some("enum"));
}

#[test]
fn door_contact_with_vibration_sensor() {
    let inst = Installation::load();
    let contact = inst.entity(DOOR, "contact").expect("contact");
    assert_eq!(contact.device_class.as_deref(), Some("door"));
    assert_eq!(inst.value(DOOR, "vibration"), Some(HaValue::Bool(false)));
    assert_eq!(
        inst.value(DOOR, "vibration_detection"),
        Some(HaValue::Bool(false))
    );
    assert_eq!(inst.value(DOOR, "vibration_sensitivity"), text("medium"));
    let sensitivity = inst.entity(DOOR, "vibration_sensitivity").expect("select");
    assert_eq!(
        sensitivity.options,
        ["high", "low", "medium", "very_high", "very_low"]
    );
}

#[test]
fn radiator_thermostat() {
    let inst = Installation::load();
    let temperature = inst.entity(TRV, "temperature").expect("temperature");
    assert_eq!(temperature.device_class.as_deref(), Some("temperature"));
    assert_eq!(temperature.translation_key, None);
    assert_eq!(temperature.state_class, Some(StateClass::Measurement));
    assert_eq!(temperature.unit.as_deref(), Some("°C"));
    assert_eq!(inst.value(TRV, "temperature"), Some(HaValue::Number(17.0)));
    assert_eq!(
        inst.value(TRV, "valve_position"),
        Some(HaValue::Number(7.0))
    );
    assert_eq!(
        inst.value(TRV, "valve_status"),
        text("valve_adaption_successful")
    );
    assert_eq!(inst.value(TRV, "child_lock"), Some(HaValue::Bool(false)));
    assert_eq!(inst.value(TRV, "displayed_temperature"), text("measured"));
    assert_eq!(inst.value(TRV, "display_direction"), text("normal"));
    let offset = inst.entity(TRV, "temperature_offset").expect("offset");
    assert_eq!(
        (offset.min, offset.max, offset.step),
        (Some(-5.0), Some(5.0), Some(0.1))
    );
    assert_eq!(offset.entity_category, Some(EntityCategory::Config));
    assert_eq!(
        inst.value(TRV, "temperature_offset"),
        Some(HaValue::Number(0.0))
    );
    let brightness = inst.entity(TRV, "display_brightness").expect("brightness");
    assert_eq!(
        (brightness.min, brightness.max, brightness.step),
        (Some(10.0), Some(100.0), Some(10.0))
    );
    assert_eq!(
        inst.value(TRV, "display_brightness"),
        Some(HaValue::Number(70.0))
    );
    // Linking has no entity
    assert!(inst.entities(TRV).iter().all(|e| e.service_id != "Linking"));
}

#[test]
fn wall_thermostat() {
    let inst = Installation::load();
    assert_eq!(inst.value(WALL, "humidity"), Some(HaValue::Number(41.97)));
    let terminal = inst.entity(WALL, "terminal_type").expect("terminal");
    assert_eq!(
        terminal.options,
        [
            "floor_sensor_displayed",
            "floor_sensor_displayed_and_used_for_regulation",
            "not_connected"
        ]
    );
    assert_eq!(inst.value(WALL, "terminal_type"), text("not_connected"));
    assert!(inst.entity(WALL, "floor_temperature").is_none());
}

#[test]
fn room_climate_control() {
    let inst = Installation::load();
    let rcc = "roomClimateControl_hz_3";
    let climate = inst.entity(rcc, "climate").expect("climate");
    assert_eq!(climate.platform, Platform::Climate);
    assert!(climate.use_device_name);
    assert_eq!(
        climate.features,
        Features::Climate {
            hvac_modes: vec![HvacMode::Auto, HvacMode::Heat, HvacMode::Off],
            preset_modes: vec!["none".into(), "boost".into()],
            min_temp: 5.0,
            max_temp: 30.0,
            target_temperature_step: 0.5,
        }
    );
    assert_eq!(
        inst.value(rcc, "climate"),
        Some(HaValue::Climate(ClimateValue {
            current_temperature: Some(16.9),
            target_temperature: Some(17.0),
            hvac_mode: Some(HvacMode::Auto),
            hvac_action: Some(HvacAction::Idle),
            preset_mode: Some("none".into()),
        }))
    );
    assert_eq!(inst.value(rcc, "temperature"), Some(HaValue::Number(16.9)));
    assert_eq!(inst.value(rcc, "summer_mode"), Some(HaValue::Bool(false)));
    assert_eq!(inst.value(rcc, "ventilation"), Some(HaValue::Bool(false)));
    assert_eq!(inst.value(rcc, "heat_demand"), Some(HaValue::Bool(false)));
    // "heat" would read Hot/Normal; demand is a plain yes/no with translated states.
    let demand = inst.entity(rcc, "heat_demand").expect("heat_demand");
    assert_eq!(demand.device_class, None);
    let device = ha_device(inst.device(rcc), &inst.rooms).expect("device");
    assert_eq!(device.name, "Bedroom");
    assert_eq!(device.suggested_area.as_deref(), Some("Bedroom"));
}

#[test]
fn smart_plug() {
    let inst = Installation::load();
    let switch = inst.entity(PLUG, "switch").expect("switch");
    assert_eq!(switch.device_class.as_deref(), Some("outlet"));
    assert!(switch.use_device_name);
    // unavailable plug: no switch state
    assert_eq!(inst.value(PLUG, "switch"), Some(HaValue::Unknown));
    let energy = inst.entity(PLUG, "energy").expect("energy");
    assert_eq!(energy.state_class, Some(StateClass::TotalIncreasing));
    assert_eq!(energy.unit.as_deref(), Some("Wh"));
    assert_eq!(inst.value(PLUG, "power"), Some(HaValue::Unknown));
    // operation listed by the live service document
    assert!(inst.entity(PLUG, "reset_energy").is_some());
    assert!(inst.entity(PLUG, "energy_yield").is_none());
    assert_eq!(inst.value(PLUG, "switch_program"), text("manual"));
}

#[test]
fn twinguard() {
    let inst = Installation::load();
    // no TemperatureLevel/HumidityLevel service: from AirQualityLevel
    assert_eq!(
        inst.value(TWINGUARD, "temperature"),
        Some(HaValue::Number(17.65))
    );
    assert_eq!(
        inst.value(TWINGUARD, "humidity"),
        Some(HaValue::Number(42.93))
    );
    assert_eq!(
        inst.value(TWINGUARD, "purity"),
        Some(HaValue::Number(610.0))
    );
    let purity = inst.entity(TWINGUARD, "purity").expect("purity");
    assert_eq!(purity.device_class.as_deref(), Some("carbon_dioxide"));
    assert_eq!(inst.value(TWINGUARD, "air_quality"), text("bad"));
    assert_eq!(
        inst.value(TWINGUARD, "air_quality_description"),
        text("cold")
    );
    assert_eq!(inst.value(TWINGUARD, "humidity_rating"), text("good"));
    assert_eq!(inst.value(TWINGUARD, "temperature_rating"), text("bad"));
    assert_eq!(inst.value(TWINGUARD, "purity_rating"), text("good"));
    assert_eq!(inst.value(TWINGUARD, "smoke_test"), text("none"));
    assert_eq!(inst.value(TWINGUARD, "smoke_sensitivity"), text("middle"));
    assert_eq!(
        inst.value(TWINGUARD, "pre_alarm"),
        Some(HaValue::Bool(true))
    );
    assert_eq!(
        inst.value(TWINGUARD, "nightly_promise"),
        Some(HaValue::Bool(true))
    );
}

#[test]
fn motion_detector() {
    let inst = Installation::load();
    assert_eq!(
        inst.value(MOTION, "illuminance"),
        Some(HaValue::Number(10.0))
    );
    assert_eq!(inst.value(MOTION, "last_motion"), Some(HaValue::Unknown));
    assert_eq!(inst.value(MOTION, "motion"), Some(HaValue::Unknown));
    // no clock: unknown; a detector that never saw motion is off
    assert_eq!(
        inst.value(MOTION, "motion_detected"),
        Some(HaValue::Unknown)
    );
    let sensor = inst
        .entity(MOTION, "motion_detected")
        .expect("motion sensor");
    let mut states = ServiceStates::for_device(MOTION, &inst.services);
    states.set_now(1_797_847_200_000);
    assert_eq!(value(&sensor, &states), HaValue::Bool(false));
    assert_eq!(inst.value(MOTION, "defect"), Some(HaValue::Bool(false)));
    let motion = inst.entity(MOTION, "motion").expect("motion");
    assert_eq!(motion.platform, Platform::Event);
    assert_eq!(motion.device_class.as_deref(), Some("motion"));
}

#[test]
fn system_services() {
    let inst = Installation::load();
    let ids = "intrusionDetectionSystem";
    let panel = inst.entity(ids, "alarm_control_panel").expect("panel");
    assert_eq!(panel.platform, Platform::AlarmControlPanel);
    assert_eq!(
        panel.sources,
        ["IntrusionDetectionControl", "SurveillanceAlarm"]
    );
    assert_eq!(
        inst.value(ids, "alarm_control_panel"),
        Some(HaValue::Alarm(AlarmState::ArmedAway))
    );
    assert_eq!(inst.value(ids, "alarm_state"), text("alarm_off"));
    assert!(inst.entity(ids, "mute").is_some());
    assert_eq!(
        inst.value("smokeDetectionSystem", "alarm_state"),
        text("alarm_off")
    );
    assert!(inst.entity("smokeDetectionSystem", "mute").is_some());
    assert_eq!(
        inst.value("smokeDetectionSystem", "smoke"),
        Some(HaValue::Bool(false))
    );
    assert!(inst.entity(TWINGUARD, "smoke").is_none());
    assert_eq!(
        inst.value("presenceSimulationService", "presence_simulation"),
        Some(HaValue::Bool(false))
    );
    assert_eq!(
        inst.value("ventilationService", "ventilation_delay"),
        Some(HaValue::Number(5.0))
    );
    let device = ha_device(inst.device(ids), &inst.rooms).expect("device");
    assert_eq!(device.name, "Intrusion Detection System");
    assert_eq!(device.via_device.as_deref(), Some("00-00-00-00-00-01"));
}

#[test]
fn faults_at_document_level() {
    let id = "hdm:ZigBee:0000000000000001";
    let services = vec![
        serde_json::json!({"@type": "DeviceServiceData", "id": "BatteryLevel", "deviceId": id,
            "faults": {"entries": [{"type": "LOW_BATTERY", "category": "WARNING"}]}}),
        serde_json::json!({"@type": "DeviceServiceData", "id": "DeviceDefect", "deviceId": id}),
    ];
    let device = serde_json::json!({"id": id, "deviceModel": "SWD2", "deviceServiceIds": ["BatteryLevel", "DeviceDefect"]});
    let states = ServiceStates::for_device(id, &services);
    let mapped = entities(&device, &services);
    let get = |role: &str| {
        mapped
            .iter()
            .find(|e| e.role == role)
            .map(|e| value(e, &states))
    };
    assert_eq!(get("battery"), Some(HaValue::Bool(true)));
    assert_eq!(get("defect"), Some(HaValue::Bool(false)));

    // a long polling update replaces the document
    let cleared = serde_json::json!({"id": "BatteryLevel", "deviceId": id});
    let mut states = states;
    states.insert_service(&cleared);
    assert_eq!(
        mapped
            .iter()
            .find(|e| e.role == "battery")
            .map(|e| value(e, &states)),
        Some(HaValue::Bool(false))
    );
}
