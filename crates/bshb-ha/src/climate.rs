//! `RoomClimateControl` → climate entity of a room.

use serde_json::{Value, json};

use crate::command::{check_range, put, unsupported};
use crate::entities::{Ctx, base};
use crate::model::{
    ClimateValue, Command, CommandError, EntityDescription, Features, HaCommand, HaValue,
    HvacAction, HvacMode, Platform,
};
use crate::states::ServiceStates;

pub(crate) const SERVICE: &str = "RoomClimateControl";
pub(crate) const ROLE: &str = "climate";
const TEMPERATURE: &str = "TemperatureLevel";
const CONTROL_MODES: &str = "ThermostatSupportedControlMode";

/// Setpoint range and step of SHC room climate controls (not part of the schema).
const MIN_TEMP: f64 = 5.0;
const MAX_TEMP: f64 = 30.0;
const TEMP_STEP: f64 = 0.5;

const PRESET_NONE: &str = "none";
const PRESET_BOOST: &str = "boost";

pub(crate) fn describe(ctx: &Ctx) -> EntityDescription {
    let mut e = base(ctx.device_id, SERVICE, ROLE, Platform::Climate);
    e.use_device_name = true;
    for source in [TEMPERATURE, CONTROL_MODES] {
        if ctx.has_service(source) {
            e.sources.push(source.to_owned());
        }
    }
    let supported: Vec<&str> = ctx
        .states
        .field(CONTROL_MODES, "supportedControlModes")
        .and_then(Value::as_array)
        .map(|modes| modes.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut hvac_modes = Vec::new();
    if supported.is_empty() || supported.contains(&"HEATING") {
        hvac_modes.extend([HvacMode::Auto, HvacMode::Heat]);
    }
    if supported.contains(&"COOLING") {
        hvac_modes.push(HvacMode::Cool);
    }
    if supported.is_empty() || supported.contains(&"OFF") {
        hvac_modes.push(HvacMode::Off);
    }
    let preset_modes = if ctx.states.flag(SERVICE, "supportsBoostMode") == Some(true) {
        vec![PRESET_NONE.to_owned(), PRESET_BOOST.to_owned()]
    } else {
        Vec::new()
    };
    e.min = Some(MIN_TEMP);
    e.max = Some(MAX_TEMP);
    e.step = Some(TEMP_STEP);
    e.features = Features::Climate {
        hvac_modes,
        preset_modes,
        min_temp: MIN_TEMP,
        max_temp: MAX_TEMP,
        target_temperature_step: TEMP_STEP,
    };
    e
}

pub(crate) fn value(entity: &EntityDescription, states: &ServiceStates) -> HaValue {
    if states.get(SERVICE).is_none() {
        return HaValue::Unknown;
    }
    let hvac_mode = hvac_mode(states);
    let hvac_action = hvac_mode.and_then(|mode| match mode {
        HvacMode::Off => Some(HvacAction::Off),
        _ => states
            .flag(SERVICE, "hasDemand")
            .map(|demand| match (demand, mode) {
                (false, _) => HvacAction::Idle,
                (true, HvacMode::Cool) => HvacAction::Cooling,
                (true, _) => HvacAction::Heating,
            }),
    });
    let has_presets = matches!(&entity.features, Features::Climate { preset_modes, .. } if !preset_modes.is_empty());
    let preset_mode = has_presets.then(|| {
        if states.flag(SERVICE, "boostMode") == Some(true) {
            PRESET_BOOST.to_owned()
        } else {
            PRESET_NONE.to_owned()
        }
    });
    HaValue::Climate(ClimateValue {
        current_temperature: states.number(TEMPERATURE, "temperature"),
        target_temperature: states.number(SERVICE, "setpointTemperature"),
        hvac_mode,
        hvac_action,
        preset_mode,
    })
}

/// Summer mode or `roomControlMode` `OFF` → off; `COOLING` → cool; otherwise the operation
/// mode: `AUTOMATIC` (schedule) → auto, `MANUAL` → heat.
fn hvac_mode(states: &ServiceStates) -> Option<HvacMode> {
    let control = states.text(SERVICE, "roomControlMode");
    if states.flag(SERVICE, "summerMode") == Some(true) || control == Some("OFF") {
        return Some(HvacMode::Off);
    }
    if control == Some("COOLING") {
        return Some(HvacMode::Cool);
    }
    match states.text(SERVICE, "operationMode")? {
        "AUTOMATIC" => Some(HvacMode::Auto),
        "MANUAL" => Some(HvacMode::Heat),
        "OFF" => Some(HvacMode::Off),
        _ => None,
    }
}

pub(crate) fn command(
    entity: &EntityDescription,
    cmd: &HaCommand,
) -> Result<Command, CommandError> {
    let Features::Climate {
        hvac_modes,
        preset_modes,
        min_temp,
        max_temp,
        ..
    } = &entity.features
    else {
        return Err(unsupported(entity, cmd));
    };
    let device = entity.device_id.as_str();
    match cmd {
        HaCommand::SetTemperature(t) => {
            check_range(*t, Some(*min_temp), Some(*max_temp))?;
            put(device, SERVICE, &[("setpointTemperature", json!(t))])
        }
        HaCommand::SetHvacMode(mode) => {
            if !hvac_modes.contains(mode) {
                return Err(CommandError::InvalidOption(format!("{mode:?}")));
            }
            put(device, SERVICE, &mode_patch(*mode))
        }
        HaCommand::TurnOn => {
            let mode = if hvac_modes.contains(&HvacMode::Heat) {
                "HEATING"
            } else {
                "COOLING"
            };
            put(
                device,
                SERVICE,
                &[
                    ("summerMode", json!(false)),
                    ("roomControlMode", json!(mode)),
                ],
            )
        }
        HaCommand::TurnOff => put(device, SERVICE, &mode_patch(HvacMode::Off)),
        HaCommand::SetPresetMode(preset) if preset_modes.contains(preset) => put(
            device,
            SERVICE,
            &[("boostMode", json!(preset == PRESET_BOOST))],
        ),
        HaCommand::SetPresetMode(preset) => Err(CommandError::InvalidOption(preset.clone())),
        _ => Err(unsupported(entity, cmd)),
    }
}

/// Every mode but off also leaves summer mode, which otherwise keeps the room off.
fn mode_patch(mode: HvacMode) -> Vec<(&'static str, Value)> {
    let leave_summer = ("summerMode", json!(false));
    match mode {
        HvacMode::Auto => vec![
            leave_summer,
            ("roomControlMode", json!("HEATING")),
            ("operationMode", json!("AUTOMATIC")),
        ],
        HvacMode::Heat => vec![
            leave_summer,
            ("roomControlMode", json!("HEATING")),
            ("operationMode", json!("MANUAL")),
        ],
        HvacMode::Cool => vec![leave_summer, ("roomControlMode", json!("COOLING"))],
        HvacMode::Off => vec![("roomControlMode", json!("OFF"))],
    }
}
