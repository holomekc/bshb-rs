//! Lights: `BinarySwitch`/`PowerSwitch` with `MultiLevelSwitch`, `HueColorTemperature` and
//! `HSBColorActuator`.

use serde_json::{Value, json};

use crate::command::{put, unsupported};
use crate::entities::{Ctx, base};
use crate::model::{
    ColorMode, Command, CommandError, EntityDescription, Features, HaCommand, HaValue, LightOn,
    LightValue, Platform,
};
use crate::spec::LIGHT_MODELS;
use crate::states::ServiceStates;

pub(crate) const ROLE: &str = "light";
const BINARY: &str = "BinarySwitch";
const POWER: &str = "PowerSwitch";
const LEVEL: &str = "MultiLevelSwitch";
const COLOR_TEMP: &str = "HueColorTemperature";
const COLOR: &str = "HSBColorActuator";

/// The on/off service a light is anchored on.
fn anchor(ctx: &Ctx) -> Option<&'static str> {
    if !LIGHT_MODELS.contains(&ctx.model) {
        return None;
    }
    [BINARY, POWER].into_iter().find(|s| ctx.has_service(s))
}

pub(crate) fn describe(ctx: &Ctx, service: &str) -> Option<EntityDescription> {
    let anchor = anchor(ctx).filter(|a| *a == service)?;
    let mut e = base(ctx.device_id, anchor, ROLE, Platform::Light);
    e.use_device_name = true;
    for extra in [LEVEL, COLOR_TEMP, COLOR] {
        if ctx.has_service(extra) {
            e.sources.push(extra.to_owned());
        }
    }
    let mut color_modes = Vec::new();
    if ctx.has_service(COLOR_TEMP) {
        color_modes.push(ColorMode::ColorTemp);
    }
    if ctx.has_service(COLOR) {
        color_modes.push(ColorMode::Rgb);
    }
    if color_modes.is_empty() {
        color_modes.push(if ctx.has_service(LEVEL) {
            ColorMode::Brightness
        } else {
            ColorMode::Onoff
        });
    }
    let range = |key: &str| {
        ctx.states
            .field(COLOR_TEMP, "colorTemperatureRange")
            .and_then(|r| r.get(key))
            .and_then(Value::as_f64)
            .and_then(mired_to_kelvin)
    };
    e.features = Features::Light {
        color_modes,
        // the warmest color has the most mired
        min_color_temp_kelvin: range("maxCt"),
        max_color_temp_kelvin: range("minCt"),
    };
    Some(e)
}

pub(crate) fn value(entity: &EntityDescription, states: &ServiceStates) -> HaValue {
    let on = match entity.service_id.as_str() {
        BINARY => states.flag(BINARY, "on"),
        POWER => states.text(POWER, "switchState").map(|s| s == "ON"),
        _ => None,
    };
    if states.get(&entity.service_id).is_none() {
        return HaValue::Unknown;
    }
    let brightness = states.number(LEVEL, "level").map(|level| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0..=255"
        )]
        let b = (level * 255.0 / 100.0).round().clamp(0.0, 255.0) as u8;
        b
    });
    let rgb = states
        .number(COLOR, "rgb")
        .filter(|v| (0.0..=f64::from(0x00FF_FFFF)).contains(v))
        .map(|v| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "range checked"
            )]
            let v = v as u32;
            let [_, r, g, b] = v.to_be_bytes();
            [r, g, b]
        });
    let color_mode = match &entity.features {
        Features::Light { color_modes, .. } if color_modes.contains(&ColorMode::Rgb) => {
            Some(ColorMode::Rgb)
        }
        Features::Light { color_modes, .. } => color_modes.first().copied(),
        _ => None,
    };
    HaValue::Light(LightValue {
        on,
        brightness,
        color_mode,
        color_temp_kelvin: states
            .number(COLOR_TEMP, "colorTemperature")
            .and_then(mired_to_kelvin),
        rgb,
    })
}

pub(crate) fn command(
    entity: &EntityDescription,
    cmd: &HaCommand,
) -> Result<Vec<Command>, CommandError> {
    let device = entity.device_id.as_str();
    let anchor = entity.service_id.as_str();
    let switch = |on: bool| match anchor {
        BINARY => put(device, BINARY, &[("on", json!(on))]),
        _ => put(
            device,
            POWER,
            &[("switchState", json!(if on { "ON" } else { "OFF" }))],
        ),
    };
    let has = |service: &str| entity.sources.iter().any(|s| s == service);
    match cmd {
        HaCommand::TurnOff
        | HaCommand::LightOn(LightOn {
            brightness: Some(0),
            ..
        }) => Ok(vec![switch(false)?]),
        HaCommand::TurnOn => Ok(vec![switch(true)?]),
        HaCommand::LightOn(on) => {
            let mut out = vec![switch(true)?];
            if let (Some(b), true) = (on.brightness, has(LEVEL)) {
                // any brightness above 0 keeps the light on
                let level = ((u32::from(b) * 100 + 127) / 255).max(1);
                out.push(put(device, LEVEL, &[("level", json!(level))])?);
            }
            if let (Some(k), true) = (on.color_temp_kelvin, has(COLOR_TEMP)) {
                let mired = mired_from_kelvin(k);
                out.push(put(
                    device,
                    COLOR_TEMP,
                    &[("colorTemperature", json!(mired))],
                )?);
            }
            if let (Some([r, g, b]), true) = (on.rgb, has(COLOR)) {
                let rgb = u32::from_be_bytes([0, r, g, b]);
                out.push(put(device, COLOR, &[("rgb", json!(rgb))])?);
            }
            Ok(out)
        }
        _ => Err(unsupported(entity, cmd)),
    }
}

fn mired_to_kelvin(mired: f64) -> Option<u32> {
    (mired > 0.0).then(|| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "positive and at most 1e6"
        )]
        let k = (1_000_000.0 / mired).round().min(1_000_000.0) as u32;
        k
    })
}

fn mired_from_kelvin(kelvin: u32) -> u32 {
    if kelvin == 0 {
        return 0;
    }
    (1_000_000 + kelvin / 2) / kelvin
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mired_conversion() {
        assert_eq!(mired_to_kelvin(153.0), Some(6536));
        assert_eq!(mired_to_kelvin(0.0), None);
        assert_eq!(mired_from_kelvin(6536), 153);
        assert_eq!(mired_from_kelvin(2000), 500);
        assert_eq!(mired_from_kelvin(0), 0);
    }
}
