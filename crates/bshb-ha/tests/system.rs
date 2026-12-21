//! The system layer applied to a (sanitized) installation.

use bshb_ha::{
    Command, EntityDescription, HaCommand, HaValue, IssueSeverity, Method, Platform, ServiceStates,
    SystemStates, UpdateValue, attributes, repair_issues, system_entities, value,
};
use serde_json::{Value, json};

struct Installation {
    devices: Vec<Value>,
    services: Vec<Value>,
    system: SystemStates,
}

impl Installation {
    fn load() -> Self {
        let json: Value =
            serde_json::from_str(include_str!("fixtures/system.json")).unwrap_or(Value::Null);
        let list = |key: &str| json[key].as_array().cloned().unwrap_or_default();
        let mut system = SystemStates::new();
        for (path, body) in json["sources"].as_object().into_iter().flatten() {
            system.insert_source(path, 200, body.clone());
        }
        system.insert_source("/devices", 200, json["devices"].clone());
        system.insert_source("/rooms", 200, json["rooms"].clone());
        // a source the controller does not offer
        system.insert_source("/heatsurplus/status", 404, Value::Null);
        Self {
            devices: list("devices"),
            services: list("services"),
            system,
        }
    }

    fn entities(&self) -> Vec<EntityDescription> {
        system_entities("hdm:Controller:0", &self.system, &self.devices)
    }

    #[expect(clippy::expect_used, reason = "test helper")]
    fn entity(&self, unique_id: &str) -> EntityDescription {
        self.entities()
            .into_iter()
            .find(|e| e.unique_id == unique_id)
            .expect("entity")
    }

    fn states(&self, entity: &EntityDescription) -> ServiceStates<'_> {
        let mut states = ServiceStates::for_device(&entity.device_id, &self.services);
        self.system.merge_into(&mut states);
        states
    }

    fn value(&self, unique_id: &str) -> HaValue {
        let entity = self.entity(unique_id);
        value(&entity, &self.states(&entity))
    }
}

#[test]
fn entities_follow_the_available_sources() {
    let ids: Vec<String> = Installation::load()
        .entities()
        .into_iter()
        .map(|e| e.unique_id)
        .collect();
    for id in [
        "hdm:Controller:0_controller_firmware",
        "hdm:Controller:0_doors_windows_open_windows",
        "hdm:Controller:0_doors_windows_open_doors",
        "hdm:Controller:0_intrusion_active_profile",
        "hdm:Controller:0_messages_messages",
        "roomClimateControl_hz_1_RoomClimateControl_schedule",
        "roomClimateControl_hz_1_temperature_drop_hz_1_temperature_drop",
        "hdm:Controller:0_automation_rule_rule-1_automation_rule",
        "hdm:ZigBee:0000000000000002_motion_light_motion_light",
    ] {
        assert!(ids.iter().any(|i| i == id), "missing {id} in {ids:#?}");
    }
    // no other contacts, no water alarm, no heat surplus
    for absent in ["open_others", "water_alarm", "heat_surplus"] {
        assert!(!ids.iter().any(|i| i.contains(absent)), "{absent}");
    }
}

#[test]
fn values_and_attributes() {
    let i = Installation::load();
    assert_eq!(
        i.value("hdm:Controller:0_doors_windows_open_windows"),
        HaValue::Number(1.0)
    );
    assert_eq!(
        i.value("hdm:Controller:0_intrusion_active_profile"),
        HaValue::Text("partial_protection".into())
    );
    assert_eq!(
        i.value("hdm:Controller:0_controller_firmware"),
        HaValue::Update(UpdateValue {
            installed_version: Some("10.0.0".into()),
            latest_version: Some("10.1.0".into()),
            in_progress: false,
        })
    );
    assert_eq!(
        i.value("roomClimateControl_hz_1_RoomClimateControl_schedule"),
        HaValue::Text("Weekdays".into())
    );
    assert_eq!(
        i.value("roomClimateControl_hz_1_RoomClimateControl_next_setpoint"),
        HaValue::Number(18.5)
    );
    let gaps = i.entity("hdm:Controller:0_intrusion_security_gaps");
    assert!(gaps.has_attributes);
    assert_eq!(
        attributes(&gaps, &i.states(&gaps))["gaps"][0]["room"],
        json!("Living room")
    );
}

#[test]
fn events_update_the_system_state() {
    let mut i = Installation::load();
    assert!(i.system.apply_event(&json!({
        "@type": "armingState", "state": "SYSTEM_ARMING", "remainingTimeUntilArmed": 29_500
    })));
    assert_eq!(
        i.value("hdm:Controller:0_intrusion_arming_time_remaining"),
        HaValue::Number(30.0)
    );
    assert!(i.system.apply_event(&json!({
        "@type": "message", "id": "00000000-0000-0000-0000-000000000001", "deleted": true
    })));
    assert_eq!(
        i.value("hdm:Controller:0_messages_messages"),
        HaValue::Number(0.0)
    );
}

#[test]
fn stateful_commands_and_repairs() {
    let i = Installation::load();
    let rule = i.entity("hdm:Controller:0_automation_rule_rule-1_automation_rule");
    assert_eq!(rule.platform, Platform::Switch);
    let off = i
        .system
        .command(&rule, &HaCommand::TurnOff)
        .unwrap_or_default();
    assert_eq!(
        off,
        [Command::Rest {
            method: Method::Put,
            path: "/automation/rules/rule-1".into(),
            body: Some(json!({
                "@type": "automationRule", "id": "rule-1", "name": "Evening",
                "enabled": false, "deleted": false
            })),
        }]
    );
    let issues = repair_issues(&i.system);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].translation_key, "device_unavailable");
    assert_eq!(issues[0].severity, IssueSeverity::Warning);
    assert_eq!(issues[0].translation_placeholders["device"], "Hall motion");
    assert_eq!(issues[0].fix.method(), Method::Delete);
}
