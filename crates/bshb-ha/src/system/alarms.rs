//! Smoke detection system (`/smoke/states/system`) and water alarm system (`/wateralarm`).

use serde_json::Value;

use super::{SMOKE_SYSTEM, SystemStates, WATER_ALARM, describe as system_entity, text};
use crate::command::unsupported;
use crate::entities::option_key;
use crate::model::{
    Command, CommandError, EntityCategory, EntityDescription, HaCommand, HaValue, Method, Platform,
};
use crate::schema;
use crate::states::ServiceStates;

pub(crate) const SMOKE: &str = "smoke_system";
pub(crate) const WATER: &str = "water_alarm";
const SMOKE_AVAILABLE: &str = "smoke_system";
const WATER_STATE: &str = "water_alarm";
const WATER_MUTE: &str = "water_alarm_mute";
const WATER_TYPE: &str = "waterAlarmSystemState";

pub(crate) fn describe(controller_id: &str, system: &SystemStates) -> Vec<EntityDescription> {
    let mut out = Vec::new();
    if system.get(SMOKE_SYSTEM).is_some() {
        let mut e = system_entity(
            controller_id,
            SMOKE,
            None,
            SMOKE_AVAILABLE,
            Platform::BinarySensor,
            &[SMOKE_SYSTEM],
        );
        e.translation_key = Some(SMOKE_AVAILABLE.to_owned());
        e.device_class = Some("connectivity".to_owned());
        e.entity_category = Some(EntityCategory::Diagnostic);
        out.push(e);
    }
    // the water alarm system exists once water leakage sensors are paired (`available`)
    if system
        .get(WATER_ALARM)
        .and_then(|d| d.get("available"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        let mut state = system_entity(
            controller_id,
            WATER,
            None,
            WATER_STATE,
            Platform::Sensor,
            &[WATER_ALARM],
        );
        state.translation_key = Some(WATER_STATE.to_owned());
        state.device_class = Some("enum".to_owned());
        state.options = schema::type_enum_values(WATER_TYPE, "state")
            .iter()
            .map(|v| option_key(v))
            .collect();
        out.push(state);
        let mut mute = system_entity(
            controller_id,
            WATER,
            None,
            WATER_MUTE,
            Platform::Button,
            &[],
        );
        mute.translation_key = Some(WATER_MUTE.to_owned());
        mute.icon = Some("mdi:volume-off".to_owned());
        out.push(mute);
    }
    out
}

pub(crate) fn value(entity: &EntityDescription, states: &ServiceStates) -> Option<HaValue> {
    match entity.role.as_str() {
        SMOKE_AVAILABLE => states
            .get(SMOKE_SYSTEM)?
            .get("systemAvailability")?
            .get("available")?
            .as_bool()
            .map(HaValue::Bool),
        WATER_STATE => {
            let key = option_key(text(states.get(WATER_ALARM)?, "state")?);
            entity.options.contains(&key).then_some(HaValue::Text(key))
        }
        _ => None,
    }
}

pub(crate) fn command(
    entity: &EntityDescription,
    cmd: &HaCommand,
) -> Result<Command, CommandError> {
    match (entity.role.as_str(), cmd) {
        (WATER_MUTE, HaCommand::Press) => Ok(Command::Rest {
            method: Method::Put,
            path: "/wateralarm/actions/mute".to_owned(),
            body: None,
        }),
        _ => Err(unsupported(entity, cmd)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn system(water_available: bool) -> SystemStates {
        let mut s = SystemStates::new();
        s.insert_source(
            SMOKE_SYSTEM,
            200,
            json!({"@type": "smoke:SystemState", "systemAvailability": {"available": true}}),
        );
        s.insert_source(
            WATER_ALARM,
            200,
            json!({"@type": WATER_TYPE, "available": water_available, "state": "WATER_ALARM"}),
        );
        s
    }

    #[test]
    fn water_alarm_only_when_available() {
        let roles = |s: &SystemStates| {
            describe("c", s)
                .into_iter()
                .map(|e| e.role)
                .collect::<Vec<_>>()
        };
        assert_eq!(roles(&system(false)), [SMOKE_AVAILABLE]);
        assert_eq!(
            roles(&system(true)),
            [SMOKE_AVAILABLE, WATER_STATE, WATER_MUTE]
        );
        assert!(describe("c", &SystemStates::new()).is_empty());
    }

    #[test]
    fn values_and_mute() {
        let s = system(true);
        let entities = describe("c", &s);
        let states = s.service_states();
        assert_eq!(value(&entities[0], &states), Some(HaValue::Bool(true)));
        assert_eq!(
            value(&entities[1], &states),
            Some(HaValue::Text("water_alarm".into()))
        );
        assert_eq!(
            entities[1].options,
            ["alarm_muted", "alarm_off", "water_alarm"]
        );
        let mute = command(&entities[2], &HaCommand::Press).expect("mute");
        assert_eq!(mute.method(), Method::Put);
        assert!(schema::has_endpoint("PUT", &mute.path()));
        assert!(command(&entities[2], &HaCommand::TurnOn).is_err());
    }
}
