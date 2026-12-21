//! `IntrusionDetectionControl` → alarm control panel.

use serde_json::json;

use crate::command::unsupported;
use crate::entities::{Ctx, base};
use crate::model::{
    AlarmState, Command, CommandError, EntityDescription, Features, HaCommand, HaValue, Method,
    Platform,
};
use crate::states::ServiceStates;

pub(crate) const SERVICE: &str = "IntrusionDetectionControl";
pub(crate) const ROLE: &str = "alarm_control_panel";
const ALARM: &str = "SurveillanceAlarm";

/// Ids of the predefined intrusion detection profiles.
const PROFILE_AWAY: &str = "0";
const PROFILE_HOME: &str = "1";
const PROFILE_CUSTOM: &str = "2";

pub(crate) fn describe(ctx: &Ctx) -> EntityDescription {
    let mut e = base(ctx.device_id, SERVICE, ROLE, Platform::AlarmControlPanel);
    e.use_device_name = true;
    if ctx.has_service(ALARM) {
        e.sources.push(ALARM.to_owned());
    }
    e.features = Features::AlarmControlPanel {
        arm_home: true,
        arm_away: true,
        arm_custom_bypass: true,
        code_arm_required: false,
    };
    e
}

pub(crate) fn value(states: &ServiceStates) -> HaValue {
    match states.text(ALARM, "value") {
        Some("ALARM_ON" | "ALARM_MUTED") => return HaValue::Alarm(AlarmState::Triggered),
        Some("PRE_ALARM") => return HaValue::Alarm(AlarmState::Pending),
        _ => {}
    }
    let state = match states.text(SERVICE, "value") {
        Some("SYSTEM_DISARMED") => AlarmState::Disarmed,
        Some("SYSTEM_ARMING") => AlarmState::Arming,
        Some("MUTE_ALARM") => AlarmState::Triggered,
        Some("SYSTEM_ARMED") => match states.text(SERVICE, "activeProfile") {
            Some(PROFILE_AWAY) => AlarmState::ArmedAway,
            Some(PROFILE_HOME) => AlarmState::ArmedHome,
            _ => AlarmState::ArmedCustomBypass,
        },
        _ => return HaValue::Unknown,
    };
    HaValue::Alarm(state)
}

pub(crate) fn command(
    entity: &EntityDescription,
    cmd: &HaCommand,
) -> Result<Command, CommandError> {
    let arm = |profile: &str| Command::Rest {
        method: Method::Post,
        path: "/intrusion/actions/arm".to_owned(),
        body: Some(json!({"@type": "armRequest", "profileId": profile})),
    };
    match cmd {
        HaCommand::ArmAway => Ok(arm(PROFILE_AWAY)),
        HaCommand::ArmHome => Ok(arm(PROFILE_HOME)),
        HaCommand::ArmCustomBypass => Ok(arm(PROFILE_CUSTOM)),
        HaCommand::Disarm => Ok(Command::Rest {
            method: Method::Post,
            path: "/intrusion/actions/disarm".to_owned(),
            body: None,
        }),
        _ => Err(unsupported(entity, cmd)),
    }
}
