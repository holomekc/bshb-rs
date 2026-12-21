//! Controller software update (`/information`) and restart.

use super::{INFORMATION, SystemStates, describe as system_entity, text};
use crate::command::unsupported;
use crate::model::{
    Command, CommandError, EntityCategory, EntityDescription, HaCommand, HaValue, Method, Platform,
    UpdateValue,
};
use crate::states::ServiceStates;

pub(crate) const FEATURE: &str = "controller";
const FIRMWARE: &str = "firmware";
const RESTART: &str = "restart";
/// Latest version when an update is announced without a version number.
const UNKNOWN_VERSION: &str = "available";

pub(crate) fn describe(controller_id: &str, system: &SystemStates) -> Vec<EntityDescription> {
    let mut out = Vec::new();
    if system.get(INFORMATION).is_some() {
        let mut update = system_entity(
            controller_id,
            FEATURE,
            None,
            FIRMWARE,
            Platform::Update,
            &[INFORMATION],
        );
        update.device_class = Some("firmware".to_owned());
        out.push(update);
    }
    let mut restart = system_entity(controller_id, FEATURE, None, RESTART, Platform::Button, &[]);
    restart.device_class = Some("restart".to_owned());
    restart.entity_category = Some(EntityCategory::Config);
    restart.enabled_by_default = false;
    out.push(restart);
    out
}

pub(crate) fn value(role: &str, states: &ServiceStates) -> Option<HaValue> {
    if role != FIRMWARE {
        return None;
    }
    let info = states.get(INFORMATION)?;
    let installed = text(info, "version").map(str::to_owned);
    let state = text(info, "updateState");
    let pending = matches!(
        state,
        Some("UPDATE_AVAILABLE" | "DOWNLOADING" | "UPDATE_IN_PROGRESS")
    );
    let latest = if pending {
        Some(
            text(info, "availableSoftwareVersion")
                .unwrap_or(UNKNOWN_VERSION)
                .to_owned(),
        )
    } else {
        installed.clone()
    };
    Some(HaValue::Update(UpdateValue {
        installed_version: installed,
        latest_version: latest,
        in_progress: matches!(state, Some("DOWNLOADING" | "UPDATE_IN_PROGRESS")),
    }))
}

pub(crate) fn command(
    entity: &EntityDescription,
    cmd: &HaCommand,
) -> Result<Command, CommandError> {
    let post = |path: &str| Command::Rest {
        method: Method::Post,
        path: path.to_owned(),
        body: None,
    };
    match (entity.role.as_str(), cmd) {
        (FIRMWARE, HaCommand::Install) => Ok(post("/rootdevices/startSoftwareUpdate")),
        (RESTART, HaCommand::Press) => Ok(post("/rootdevices/reboot")),
        _ => Err(unsupported(entity, cmd)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::schema;

    fn info(body: serde_json::Value) -> SystemStates {
        let mut s = SystemStates::new();
        s.insert_source(INFORMATION, 200, body);
        s
    }

    #[test]
    fn update_values() {
        let current = info(json!({"version": "1.0", "updateState": "NO_UPDATE_AVAILABLE"}));
        assert_eq!(
            value(FIRMWARE, &current.service_states()),
            Some(HaValue::Update(UpdateValue {
                installed_version: Some("1.0".into()),
                latest_version: Some("1.0".into()),
                in_progress: false,
            }))
        );
        let available = info(
            json!({"version": "1.0", "updateState": "UPDATE_AVAILABLE", "availableSoftwareVersion": "1.1"}),
        );
        let Some(HaValue::Update(v)) = value(FIRMWARE, &available.service_states()) else {
            panic!("update value");
        };
        assert_eq!(v.latest_version.as_deref(), Some("1.1"));
        assert!(!v.in_progress);
        let running = info(json!({"version": "1.0", "updateState": "UPDATE_IN_PROGRESS"}));
        let Some(HaValue::Update(v)) = value(FIRMWARE, &running.service_states()) else {
            panic!("update value");
        };
        assert_eq!(v.latest_version.as_deref(), Some(UNKNOWN_VERSION));
        assert!(v.in_progress);
        assert_eq!(value(RESTART, &running.service_states()), None);
    }

    #[test]
    fn entities_and_commands() {
        let entities = describe("c", &info(json!({})));
        assert_eq!(entities[0].platform, Platform::Update);
        assert_eq!(entities[0].unique_id, "c_controller_firmware");
        assert!(!entities[1].enabled_by_default);
        assert_eq!(describe("c", &SystemStates::new()).len(), 1);
        for (entity, cmd) in [
            (&entities[0], HaCommand::Install),
            (&entities[1], HaCommand::Press),
        ] {
            let c = command(entity, &cmd).expect("command");
            assert!(schema::has_endpoint("POST", &c.path()), "{}", c.path());
        }
        assert!(command(&entities[1], &HaCommand::Install).is_err());
    }
}
