//! `ShutterControl` → cover.

use serde_json::json;

use crate::command::{put, unsupported};
use crate::entities::{Ctx, base};
use crate::model::{
    Command, CommandError, CoverState, CoverValue, EntityDescription, Features, HaCommand, HaValue,
    Platform,
};
use crate::states::ServiceStates;

pub(crate) const SERVICE: &str = "ShutterControl";
pub(crate) const ROLE: &str = "cover";

pub(crate) fn describe(ctx: &Ctx) -> EntityDescription {
    let mut e = base(ctx.device_id, SERVICE, ROLE, Platform::Cover);
    e.use_device_name = true;
    e.device_class = Some(
        match ctx.model {
            "MICROMODULE_AWNING" => "awning",
            "MICROMODULE_BLINDS" => "blind",
            _ => "shutter",
        }
        .to_owned(),
    );
    e.features = Features::Cover {
        set_position: true,
        stop: true,
    };
    e
}

/// `level` is 0.0 (closed) ..= 1.0 (open).
pub(crate) fn value(states: &ServiceStates) -> HaValue {
    if states.get(SERVICE).is_none() {
        return HaValue::Unknown;
    }
    let position = states.number(SERVICE, "level").map(|level| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0..=100"
        )]
        let percent = (level * 100.0).round().clamp(0.0, 100.0) as u8;
        percent
    });
    let state = match states.text(SERVICE, "operationState") {
        Some("OPENING") => Some(CoverState::Opening),
        Some("CLOSING") => Some(CoverState::Closing),
        _ => position.map(|p| {
            if p == 0 {
                CoverState::Closed
            } else {
                CoverState::Open
            }
        }),
    };
    HaValue::Cover(CoverValue { position, state })
}

pub(crate) fn command(
    entity: &EntityDescription,
    cmd: &HaCommand,
) -> Result<Command, CommandError> {
    let device = entity.device_id.as_str();
    match cmd {
        HaCommand::OpenCover => put(device, SERVICE, &[("level", json!(1.0))]),
        HaCommand::CloseCover => put(device, SERVICE, &[("level", json!(0.0))]),
        HaCommand::StopCover => put(device, SERVICE, &[("operationState", json!("STOPPED"))]),
        HaCommand::SetCoverPosition(p) if *p <= 100 => {
            put(device, SERVICE, &[("level", json!(f64::from(*p) / 100.0))])
        }
        HaCommand::SetCoverPosition(p) => Err(CommandError::OutOfRange {
            value: f64::from(*p),
            min: 0.0,
            max: 100.0,
        }),
        _ => Err(unsupported(entity, cmd)),
    }
}
