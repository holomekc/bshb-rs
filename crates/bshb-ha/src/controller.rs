//! Controller-level entities: scenarios (buttons) and user-defined states (switches).

use serde_json::{Value, json};

use crate::command::unsupported;
use crate::entities::base;
use crate::model::{
    Command, CommandError, EntityDescription, HaCommand, HaValue, Method, Platform, encode_segment,
};
use crate::states::ServiceStates;

pub(crate) const SCENARIO_ROLE: &str = "scenario";
pub(crate) const USER_DEFINED_STATE_ROLE: &str = "user_defined_state";
const SCENARIO_PREFIX: &str = "scenario:";
const USER_DEFINED_STATE_PREFIX: &str = "userdefinedstate:";

/// Key under which a user-defined state document (`/userdefinedstates` entry or long polling
/// result) is inserted into [`ServiceStates`].
pub fn user_defined_state_key(id: &str) -> String {
    format!("{USER_DEFINED_STATE_PREFIX}{id}")
}

/// One button per scenario (`/scenarios`), attached to the controller device.
pub fn scenario_entities(controller_id: &str, scenarios: &[Value]) -> Vec<EntityDescription> {
    scenarios
        .iter()
        .filter_map(|s| {
            let id = s.get("id").and_then(Value::as_str)?;
            let mut e = base(
                controller_id,
                &format!("{SCENARIO_PREFIX}{id}"),
                SCENARIO_ROLE,
                Platform::Button,
            );
            e.unique_id = format!("{controller_id}_scenario_{id}");
            e.name = Some(
                s.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_owned(),
            );
            e.icon = Some("mdi:play-circle-outline".to_owned());
            e.sources.clear();
            Some(e)
        })
        .collect()
}

/// One switch per user-defined state (`/userdefinedstates`), attached to the controller device.
pub fn user_defined_state_entities(
    controller_id: &str,
    states: &[Value],
) -> Vec<EntityDescription> {
    states
        .iter()
        .filter(|s| s.get("deleted").and_then(Value::as_bool) != Some(true))
        .filter_map(|s| {
            let id = s.get("id").and_then(Value::as_str)?;
            let mut e = base(
                controller_id,
                &user_defined_state_key(id),
                USER_DEFINED_STATE_ROLE,
                Platform::Switch,
            );
            e.unique_id = format!("{controller_id}_userdefinedstate_{id}");
            e.name = Some(
                s.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_owned(),
            );
            e.icon = Some("mdi:toggle-switch-outline".to_owned());
            Some(e)
        })
        .collect()
}

pub(crate) fn user_defined_state_value(
    entity: &EntityDescription,
    states: &ServiceStates,
) -> HaValue {
    states
        .flag(&entity.service_id, "state")
        .map_or(HaValue::Unknown, HaValue::Bool)
}

pub(crate) fn command(
    entity: &EntityDescription,
    cmd: &HaCommand,
) -> Result<Command, CommandError> {
    let service = entity.service_id.as_str();
    match (entity.role.as_str(), cmd) {
        (SCENARIO_ROLE, HaCommand::Press) => {
            let id = service.strip_prefix(SCENARIO_PREFIX).unwrap_or(service);
            Ok(Command::Rest {
                method: Method::Post,
                path: format!("/scenarios/{}/triggers", encode_segment(id)),
                body: None,
            })
        }
        (USER_DEFINED_STATE_ROLE, HaCommand::TurnOn | HaCommand::TurnOff) => {
            let id = service
                .strip_prefix(USER_DEFINED_STATE_PREFIX)
                .unwrap_or(service);
            Ok(Command::Rest {
                method: Method::Put,
                path: format!("/userdefinedstates/{}/state", encode_segment(id)),
                body: Some(json!(matches!(cmd, HaCommand::TurnOn))),
            })
        }
        _ => Err(unsupported(entity, cmd)),
    }
}
