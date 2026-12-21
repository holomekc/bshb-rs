//! Automation rules (`/automation/rules`), motion lights (`/motionlights`) and air purity
//! guardians (`/airquality/airpurityguardian`): enable switches (plus a trigger button per
//! rule). Switches rewrite the whole resource with `enabled` changed.

use serde_json::{Value, json};

use super::heating::writable;
use super::{
    AIR_PURITY_GUARDIAN, AUTOMATION_RULES, MOTION_LIGHTS, SystemStates, describe as system_entity,
    find, items, require, room_device, text,
};
use crate::command::unsupported;
use crate::model::{
    Command, CommandError, EntityDescription, HaCommand, HaValue, Method, Platform, encode_segment,
};
use crate::states::ServiceStates;

const RULE: &str = "automation_rule";
const RULE_TRIGGER: &str = "automation_rule_trigger";
const MOTION_LIGHT: &str = "motion_light";
const GUARDIAN: &str = "air_purity_guardian";
const GUARDIAN_PREFIX: &str = "airPurityGuardian_";

/// `(feature, source path, schema @type)` of the enable switches.
const RESOURCES: &[(&str, &str, &str)] = &[
    (RULE, AUTOMATION_RULES, "automationRule"),
    (MOTION_LIGHT, MOTION_LIGHTS, "motionlight"),
    (GUARDIAN, AIR_PURITY_GUARDIAN, "airPurityGuardian"),
];

fn resource(feature: &str) -> Option<(&'static str, &'static str)> {
    RESOURCES
        .iter()
        .find(|(f, ..)| *f == feature)
        .map(|(_, path, type_name)| (*path, *type_name))
}

fn known_device(devices: &[Value], id: &str) -> bool {
    devices.iter().any(|d| text(d, "id") == Some(id))
}

pub(crate) fn describe(
    controller_id: &str,
    system: &SystemStates,
    devices: &[Value],
) -> Vec<EntityDescription> {
    let mut out = Vec::new();
    for rule in items(system.get(AUTOMATION_RULES)) {
        let Some(id) = text(rule, "id") else {
            continue;
        };
        let name = text(rule, "name").unwrap_or(id).to_owned();
        let mut switch = system_entity(
            controller_id,
            RULE,
            Some(id),
            RULE,
            Platform::Switch,
            &[AUTOMATION_RULES],
        );
        switch.name = Some(name.clone());
        switch.icon = Some("mdi:robot-outline".to_owned());
        out.push(switch);
        let mut trigger = system_entity(
            controller_id,
            RULE,
            Some(id),
            RULE_TRIGGER,
            Platform::Button,
            &[],
        );
        trigger.name = Some(name);
        trigger.icon = Some("mdi:play-circle-outline".to_owned());
        out.push(trigger);
    }
    for light in items(system.get(MOTION_LIGHTS)) {
        let Some(id) = text(light, "id") else {
            continue;
        };
        // the motion light belongs to its motion detector
        let device = text(light, "motionDetectorId").unwrap_or(id);
        if !known_device(devices, device) {
            continue;
        }
        let mut e = system_entity(
            device,
            MOTION_LIGHT,
            Some(id),
            MOTION_LIGHT,
            Platform::Switch,
            &[MOTION_LIGHTS],
        );
        e.translation_key = Some(MOTION_LIGHT.to_owned());
        e.icon = Some("mdi:lightbulb-auto-outline".to_owned());
        out.push(e);
    }
    for guardian in items(system.get(AIR_PURITY_GUARDIAN)) {
        let Some(id) = text(guardian, "id") else {
            continue;
        };
        let room = id.strip_prefix(GUARDIAN_PREFIX).unwrap_or(id);
        let device = room_device(devices, room, &["AirQualityLevel", "RoomClimateControl"]);
        let mut e = system_entity(
            device.unwrap_or(controller_id),
            GUARDIAN,
            Some(id),
            GUARDIAN,
            Platform::Switch,
            &[AIR_PURITY_GUARDIAN],
        );
        // on the room's device the translated name fits, on the controller the room name
        if device.is_some() {
            e.translation_key = Some(GUARDIAN.to_owned());
        } else {
            e.name = Some(text(guardian, "name").unwrap_or(id).to_owned());
        }
        e.icon = Some("mdi:air-filter".to_owned());
        out.push(e);
    }
    out
}

pub(crate) fn value(feature: &str, item: Option<&str>, states: &ServiceStates) -> Option<HaValue> {
    let (path, _) = resource(feature)?;
    find(states.get(path), "id", item?)?
        .get("enabled")?
        .as_bool()
        .map(HaValue::Bool)
}

pub(crate) fn command(
    feature: &str,
    item: Option<&str>,
    entity: &EntityDescription,
    cmd: &HaCommand,
    system: Option<&SystemStates>,
) -> Option<Result<Command, CommandError>> {
    let (path, type_name) = resource(feature)?;
    let id = item.unwrap_or_default();
    Some(match (entity.role.as_str(), cmd) {
        (RULE_TRIGGER, HaCommand::Press) => Ok(Command::Rest {
            method: Method::Put,
            path: format!("{AUTOMATION_RULES}/{}/trigger", encode_segment(id)),
            body: None,
        }),
        (RULE | MOTION_LIGHT | GUARDIAN, HaCommand::TurnOn | HaCommand::TurnOff) => enable(
            path,
            type_name,
            id,
            matches!(cmd, HaCommand::TurnOn),
            entity,
            system,
        ),
        _ => Err(unsupported(entity, cmd)),
    })
}

/// `PUT <path>/<id>` with the current document and `enabled` set.
fn enable(
    path: &str,
    type_name: &str,
    id: &str,
    on: bool,
    entity: &EntityDescription,
    system: Option<&SystemStates>,
) -> Result<Command, CommandError> {
    writable(type_name, "enabled")?;
    let mut doc = find(require(entity, system)?.get(path), "id", id)
        .cloned()
        .ok_or_else(|| CommandError::StateUnavailable {
            unique_id: entity.unique_id.clone(),
        })?;
    if let Some(map) = doc.as_object_mut() {
        map.insert("enabled".to_owned(), json!(on));
    }
    Ok(Command::Rest {
        method: Method::Put,
        path: format!("{path}/{}", encode_segment(id)),
        body: Some(doc),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema;

    const MOTION: &str = "hdm:ZigBee:motion";

    fn devices() -> Vec<Value> {
        vec![
            json!({"id": MOTION, "roomId": "hz_1", "deviceServiceIds": ["LatestMotion"]}),
            json!({"id": "twinguard", "roomId": "hz_1", "deviceServiceIds": ["AirQualityLevel"]}),
        ]
    }

    fn system() -> SystemStates {
        let mut s = SystemStates::new();
        s.insert_source(
            AUTOMATION_RULES,
            200,
            json!([
                {"@type": "automationRule", "id": "r1", "name": "Night", "enabled": true, "automationTriggers": []},
                {"@type": "automationRule", "id": "r2", "deleted": true}
            ]),
        );
        s.insert_source(
            MOTION_LIGHTS,
            200,
            json!([
                {"@type": "motionlight", "id": MOTION, "motionDetectorId": MOTION, "enabled": false, "brightness": 100},
                {"@type": "motionlight", "id": "hdm:ZigBee:gone", "enabled": true}
            ]),
        );
        s.insert_source(
            AIR_PURITY_GUARDIAN,
            200,
            json!([
                {"@type": "airPurityGuardian", "id": "airPurityGuardian_hz_1", "name": "Living room", "enabled": true},
                {"@type": "airPurityGuardian", "id": "airPurityGuardian_hz_2", "name": "Office", "enabled": false}
            ]),
        );
        s
    }

    fn entities() -> Vec<EntityDescription> {
        describe("c", &system(), &devices())
    }

    #[test]
    fn entities_per_resource() {
        let ids: Vec<(String, Option<String>)> = entities()
            .into_iter()
            .map(|e| (e.unique_id, e.name))
            .collect();
        assert_eq!(
            ids,
            [
                (
                    "c_automation_rule_r1_automation_rule".into(),
                    Some("Night".into())
                ),
                (
                    "c_automation_rule_r1_automation_rule_trigger".into(),
                    Some("Night".into())
                ),
                ("hdm:ZigBee:motion_motion_light_motion_light".into(), None),
                (
                    "twinguard_air_purity_guardian_airPurityGuardian_hz_1_air_purity_guardian"
                        .into(),
                    None
                ),
                (
                    "c_air_purity_guardian_airPurityGuardian_hz_2_air_purity_guardian".into(),
                    Some("Office".into())
                ),
            ]
        );
    }

    #[test]
    fn enabled_values() {
        let system = system();
        let states = system.service_states();
        assert_eq!(value(RULE, Some("r1"), &states), Some(HaValue::Bool(true)));
        assert_eq!(
            value(MOTION_LIGHT, Some(MOTION), &states),
            Some(HaValue::Bool(false))
        );
        assert_eq!(
            value(GUARDIAN, Some("airPurityGuardian_hz_2"), &states),
            Some(HaValue::Bool(false))
        );
        assert_eq!(value(RULE, Some("r2"), &states), None);
        assert_eq!(value("heat_surplus", None, &states), None);
    }

    #[test]
    fn switches_rewrite_the_resource() {
        let system = system();
        let all = entities();
        let rule = &all[0];
        let cmd = command(RULE, Some("r1"), rule, &HaCommand::TurnOff, Some(&system))
            .expect("handled")
            .expect("command");
        assert_eq!(cmd.method(), Method::Put);
        assert_eq!(cmd.path(), "/automation/rules/r1");
        assert_eq!(
            cmd.body(),
            Some(
                &json!({"@type": "automationRule", "id": "r1", "name": "Night", "enabled": false, "automationTriggers": []})
            )
        );
        assert!(schema::has_endpoint("PUT", "/automation/rules/{id}"));
        let light = command(
            MOTION_LIGHT,
            Some(MOTION),
            &all[2],
            &HaCommand::TurnOn,
            Some(&system),
        )
        .expect("handled")
        .expect("command");
        assert_eq!(light.path(), "/motionlights/hdm:ZigBee:motion");
        assert_eq!(light.body().map(|b| &b["brightness"]), Some(&json!(100)));
        assert!(schema::has_endpoint("PUT", "/motionlights/{id}"));
        let guardian = command(
            GUARDIAN,
            Some("airPurityGuardian_hz_1"),
            &all[3],
            &HaCommand::TurnOff,
            Some(&system),
        )
        .expect("handled")
        .expect("command");
        assert_eq!(
            guardian.path(),
            "/airquality/airpurityguardian/airPurityGuardian_hz_1"
        );
        assert!(schema::has_endpoint(
            "PUT",
            "/airquality/airpurityguardian/{id}"
        ));
        assert!(matches!(
            command(RULE, Some("r1"), rule, &HaCommand::TurnOn, None),
            Some(Err(CommandError::StateUnavailable { .. }))
        ));
        assert!(matches!(
            command(RULE, Some("r9"), rule, &HaCommand::TurnOn, Some(&system)),
            Some(Err(CommandError::StateUnavailable { .. }))
        ));
    }

    #[test]
    fn rule_trigger_button() {
        let all = entities();
        let press = command(RULE, Some("r1"), &all[1], &HaCommand::Press, None)
            .expect("handled")
            .expect("command");
        assert_eq!(press.path(), "/automation/rules/r1/trigger");
        assert!(schema::has_endpoint(
            "PUT",
            "/automation/rules/{id}/trigger"
        ));
        assert!(matches!(
            command(RULE, Some("r1"), &all[1], &HaCommand::TurnOn, None),
            Some(Err(CommandError::Unsupported { .. }))
        ));
        assert!(command("other", None, &all[1], &HaCommand::Press, None).is_none());
    }
}
