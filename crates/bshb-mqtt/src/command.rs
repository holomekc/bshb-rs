//! Parsing of MQTT command payloads into Home Assistant commands.

use bshb_ha::{EntityDescription, HaCommand, HvacMode, LightOn, Platform};
use serde::Deserialize;

/// Command attribute topics (`<entity>/<sub>/set`).
pub const TEMPERATURE: &str = "temperature";
pub const MODE: &str = "mode";
pub const PRESET: &str = "preset";
pub const POSITION: &str = "position";

/// Payloads of covers and alarm panels (Home Assistant defaults).
pub const OPEN: &str = "OPEN";
pub const CLOSE: &str = "CLOSE";
pub const STOP: &str = "STOP";
pub const ARM_HOME: &str = "ARM_HOME";
pub const ARM_AWAY: &str = "ARM_AWAY";
pub const ARM_CUSTOM_BYPASS: &str = "ARM_CUSTOM_BYPASS";
pub const DISARM: &str = "DISARM";

/// Error of [`parse`].
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ParseError {
    #[error("{0} entities take no commands")]
    ReadOnly(&'static str),
    #[error("unknown command topic attribute {0:?}")]
    UnknownAttribute(String),
    #[error("invalid payload {0:?}")]
    InvalidPayload(String),
}

/// The command an MQTT message on the command topic of `entity` (attribute `sub`) asks for.
pub fn parse(
    entity: &EntityDescription,
    sub: Option<&str>,
    payload: &str,
) -> Result<HaCommand, ParseError> {
    let text = payload.trim();
    let invalid = || ParseError::InvalidPayload(payload.to_owned());
    match (entity.platform, sub) {
        (Platform::Switch, None) => match text.to_ascii_uppercase().as_str() {
            "ON" => Ok(HaCommand::TurnOn),
            "OFF" => Ok(HaCommand::TurnOff),
            _ => Err(invalid()),
        },
        (Platform::Button, None) => Ok(HaCommand::Press),
        (Platform::Update, None) if text.eq_ignore_ascii_case("INSTALL") => Ok(HaCommand::Install),
        (Platform::Number, None) => float(text).map(HaCommand::SetValue).ok_or_else(invalid),
        (Platform::Select, None) if !text.is_empty() => {
            Ok(HaCommand::SelectOption(text.to_owned()))
        }
        (Platform::Climate, Some(TEMPERATURE)) => float(text)
            .map(HaCommand::SetTemperature)
            .ok_or_else(invalid),
        (Platform::Climate, Some(MODE)) => {
            serde_json::from_value::<HvacMode>(serde_json::Value::String(text.to_ascii_lowercase()))
                .map(HaCommand::SetHvacMode)
                .map_err(|_| invalid())
        }
        (Platform::Climate, Some(PRESET)) if !text.is_empty() => {
            Ok(HaCommand::SetPresetMode(text.to_owned()))
        }
        (Platform::AlarmControlPanel, None) => match text {
            ARM_HOME => Ok(HaCommand::ArmHome),
            ARM_AWAY => Ok(HaCommand::ArmAway),
            ARM_CUSTOM_BYPASS => Ok(HaCommand::ArmCustomBypass),
            DISARM => Ok(HaCommand::Disarm),
            _ => Err(invalid()),
        },
        (Platform::Cover, None) => match text {
            OPEN => Ok(HaCommand::OpenCover),
            CLOSE => Ok(HaCommand::CloseCover),
            STOP => Ok(HaCommand::StopCover),
            _ => Err(invalid()),
        },
        (Platform::Cover, Some(POSITION)) => float(text)
            .filter(|p| (0.0..=100.0).contains(p))
            .map(|p| {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "checked to be within 0..=100"
                )]
                let p = p.round() as u8;
                HaCommand::SetCoverPosition(p)
            })
            .ok_or_else(invalid),
        (Platform::Light, None) => light(text).ok_or_else(invalid),
        (Platform::Sensor, _) => Err(ParseError::ReadOnly("sensor")),
        (Platform::BinarySensor, _) => Err(ParseError::ReadOnly("binary_sensor")),
        (Platform::Event, _) => Err(ParseError::ReadOnly("event")),
        (_, Some(sub)) => Err(ParseError::UnknownAttribute(sub.to_owned())),
        (_, None) => Err(invalid()),
    }
}

fn float(text: &str) -> Option<f64> {
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Command of the Home Assistant JSON light schema (color temperature in Kelvin).
#[derive(Debug, Deserialize)]
struct LightCommand {
    state: Option<String>,
    brightness: Option<f64>,
    color_temp: Option<f64>,
    color: Option<Rgb>,
}

#[derive(Debug, Deserialize)]
struct Rgb {
    r: f64,
    g: f64,
    b: f64,
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to the target range"
)]
fn byte(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

fn light(text: &str) -> Option<HaCommand> {
    let cmd: LightCommand = serde_json::from_str(text).ok()?;
    match cmd.state.as_deref().map(str::to_ascii_uppercase).as_deref() {
        Some("OFF") => return Some(HaCommand::TurnOff),
        Some("ON") | None => {}
        Some(_) => return None,
    }
    let on = LightOn {
        brightness: cmd.brightness.filter(|b| b.is_finite()).map(byte),
        color_temp_kelvin: cmd
            .color_temp
            .filter(|k| k.is_finite() && *k > 0.0)
            .map(|k| {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "positive and clamped"
                )]
                let k = k.round().min(1_000_000.0) as u32;
                k
            }),
        rgb: cmd.color.map(|c| [byte(c.r), byte(c.g), byte(c.b)]),
    };
    if on == LightOn::default() {
        Some(HaCommand::TurnOn)
    } else {
        Some(HaCommand::LightOn(on))
    }
}

#[cfg(test)]
mod tests {
    use bshb_ha::entities;
    use serde_json::json;

    use super::*;

    fn entity(platform: Platform) -> EntityDescription {
        let device =
            json!({"id": "d", "deviceModel": "PLUG_COMPACT", "deviceServiceIds": ["PowerSwitch"]});
        let mut e = entities(&device, &[]).remove(0);
        e.platform = platform;
        e
    }

    fn ok(platform: Platform, sub: Option<&str>, payload: &str) -> HaCommand {
        parse(&entity(platform), sub, payload).unwrap()
    }

    #[test]
    fn simple_platforms() {
        assert_eq!(ok(Platform::Switch, None, "ON"), HaCommand::TurnOn);
        assert_eq!(ok(Platform::Switch, None, " off "), HaCommand::TurnOff);
        assert_eq!(ok(Platform::Button, None, "PRESS"), HaCommand::Press);
        assert_eq!(ok(Platform::Number, None, "1.5"), HaCommand::SetValue(1.5));
        assert_eq!(
            ok(Platform::Select, None, "reversed"),
            HaCommand::SelectOption("reversed".into())
        );
        assert!(parse(&entity(Platform::Switch), None, "toggle").is_err());
        assert!(parse(&entity(Platform::Number), None, "NaN").is_err());
        assert!(parse(&entity(Platform::Number), None, "x").is_err());
        assert!(parse(&entity(Platform::Select), None, "").is_err());
        assert_eq!(
            parse(&entity(Platform::Sensor), None, "1"),
            Err(ParseError::ReadOnly("sensor"))
        );
        assert_eq!(
            parse(&entity(Platform::Event), None, "1"),
            Err(ParseError::ReadOnly("event"))
        );
        assert_eq!(
            parse(&entity(Platform::Switch), Some("x"), "ON"),
            Err(ParseError::UnknownAttribute("x".into()))
        );
    }

    #[test]
    fn climate() {
        assert_eq!(
            ok(Platform::Climate, Some("temperature"), "21.5"),
            HaCommand::SetTemperature(21.5)
        );
        assert_eq!(
            ok(Platform::Climate, Some("mode"), "heat"),
            HaCommand::SetHvacMode(HvacMode::Heat)
        );
        assert_eq!(
            ok(Platform::Climate, Some("preset"), "boost"),
            HaCommand::SetPresetMode("boost".into())
        );
        assert!(parse(&entity(Platform::Climate), Some("mode"), "dry").is_err());
        assert!(parse(&entity(Platform::Climate), None, "x").is_err());
    }

    #[test]
    fn alarm_and_cover() {
        assert_eq!(
            ok(Platform::AlarmControlPanel, None, "ARM_HOME"),
            HaCommand::ArmHome
        );
        assert_eq!(
            ok(Platform::AlarmControlPanel, None, "ARM_AWAY"),
            HaCommand::ArmAway
        );
        assert_eq!(
            ok(Platform::AlarmControlPanel, None, "ARM_CUSTOM_BYPASS"),
            HaCommand::ArmCustomBypass
        );
        assert_eq!(
            ok(Platform::AlarmControlPanel, None, "DISARM"),
            HaCommand::Disarm
        );
        assert!(parse(&entity(Platform::AlarmControlPanel), None, "ARM_NIGHT").is_err());
        assert_eq!(ok(Platform::Cover, None, "OPEN"), HaCommand::OpenCover);
        assert_eq!(ok(Platform::Cover, None, "CLOSE"), HaCommand::CloseCover);
        assert_eq!(ok(Platform::Cover, None, "STOP"), HaCommand::StopCover);
        assert_eq!(
            ok(Platform::Cover, Some("position"), "42"),
            HaCommand::SetCoverPosition(42)
        );
        assert!(parse(&entity(Platform::Cover), Some("position"), "101").is_err());
    }

    #[test]
    fn light_json() {
        assert_eq!(
            ok(Platform::Light, None, r#"{"state":"OFF"}"#),
            HaCommand::TurnOff
        );
        assert_eq!(
            ok(Platform::Light, None, r#"{"state":"ON"}"#),
            HaCommand::TurnOn
        );
        assert_eq!(
            ok(
                Platform::Light,
                None,
                r#"{"state":"ON","brightness":128,"color_temp":2700,"color":{"r":255,"g":0.4,"b":300}}"#
            ),
            HaCommand::LightOn(LightOn {
                brightness: Some(128),
                color_temp_kelvin: Some(2700),
                rgb: Some([255, 0, 255]),
            })
        );
        assert!(parse(&entity(Platform::Light), None, "ON").is_err());
        assert!(parse(&entity(Platform::Light), None, r#"{"state":"BLINK"}"#).is_err());
    }
}
