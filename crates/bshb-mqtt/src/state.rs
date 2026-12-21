//! MQTT state payloads of entity values.
//!
//! Simple platforms publish plain payloads (`ON`/`OFF`, numbers, option keys); `None` marks
//! an unknown value, which Home Assistant's MQTT platforms understand. Climate, cover and
//! light publish one JSON object that the discovery templates read.

use bshb_ha::{
    AlarmState, ClimateValue, ColorMode, CoverValue, EntityDescription, HaValue, LightValue,
    Platform,
};
use serde_json::{Map, Value, json};

/// Payload Home Assistant reads as an unknown state.
pub const UNKNOWN: &str = "None";
pub const ON: &str = "ON";
pub const OFF: &str = "OFF";

/// What to publish for an entity value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatePayload {
    /// Retained state.
    Retained(String),
    /// Event entity: published (not retained) whenever `id` changes; `None` while no event is
    /// known.
    Event(Option<EventPayload>),
    /// The platform has no state (buttons).
    Stateless,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventPayload {
    /// Changes with every new event.
    pub id: String,
    pub payload: String,
}

/// The payload of `value` for `entity`.
pub fn payload(entity: &EntityDescription, value: &HaValue) -> StatePayload {
    let retained = |s: String| StatePayload::Retained(s);
    match entity.platform {
        Platform::Button => StatePayload::Stateless,
        Platform::Event => StatePayload::Event(match value {
            HaValue::Event(event) => Some(EventPayload {
                id: event.id.clone(),
                payload: json!({"event_type": event.event_type}).to_string(),
            }),
            _ => None,
        }),
        Platform::Climate => retained(match value {
            HaValue::Climate(c) => climate(c),
            _ => climate(&ClimateValue::default()),
        }),
        Platform::Cover => retained(match value {
            HaValue::Cover(c) => cover(c),
            _ => cover(&CoverValue::default()),
        }),
        Platform::Light => retained(match value {
            HaValue::Light(l) => light(l),
            _ => light(&LightValue::default()),
        }),
        Platform::AlarmControlPanel => retained(match value {
            HaValue::Alarm(state) => alarm(*state).to_owned(),
            _ => UNKNOWN.to_owned(),
        }),
        Platform::Update => retained(match value {
            HaValue::Update(u) => json!({
                "installed_version": u.installed_version,
                "latest_version": u.latest_version,
                "in_progress": u.in_progress,
            })
            .to_string(),
            _ => json!({"installed_version": null, "latest_version": null}).to_string(),
        }),
        Platform::BinarySensor
        | Platform::Switch
        | Platform::Sensor
        | Platform::Number
        | Platform::Select => retained(plain(value)),
    }
}

fn plain(value: &HaValue) -> String {
    match value {
        HaValue::Bool(true) => ON.to_owned(),
        HaValue::Bool(false) => OFF.to_owned(),
        HaValue::Number(n) => number(*n),
        HaValue::Text(t) => t.clone(),
        _ => UNKNOWN.to_owned(),
    }
}

/// Finite numbers as JSON numbers, everything else unknown.
fn number(n: f64) -> String {
    if n.is_finite() {
        n.to_string()
    } else {
        UNKNOWN.to_owned()
    }
}

fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn climate(c: &ClimateValue) -> String {
    json!({
        "current_temperature": c.current_temperature,
        "target_temperature": c.target_temperature,
        "hvac_mode": to_value(&c.hvac_mode),
        "hvac_action": to_value(&c.hvac_action),
        "preset_mode": c.preset_mode,
    })
    .to_string()
}

fn cover(c: &CoverValue) -> String {
    json!({"position": c.position, "state": to_value(&c.state)}).to_string()
}

pub(crate) fn alarm(state: AlarmState) -> &'static str {
    match state {
        AlarmState::Disarmed => "disarmed",
        AlarmState::ArmedHome => "armed_home",
        AlarmState::ArmedAway => "armed_away",
        AlarmState::ArmedCustomBypass => "armed_custom_bypass",
        AlarmState::Arming => "arming",
        AlarmState::Pending => "pending",
        AlarmState::Triggered => "triggered",
    }
}

/// Home Assistant JSON light state; color temperatures in Kelvin.
fn light(l: &LightValue) -> String {
    let mut out = Map::new();
    out.insert(
        "state".into(),
        match l.on {
            Some(true) => json!(ON),
            Some(false) => json!(OFF),
            None => Value::Null,
        },
    );
    if let Some(b) = l.brightness {
        out.insert("brightness".into(), json!(b));
    }
    if let Some(mode) = l.color_mode {
        out.insert("color_mode".into(), json!(color_mode(mode)));
    }
    if let Some(k) = l.color_temp_kelvin {
        out.insert("color_temp".into(), json!(k));
    }
    if let Some([r, g, b]) = l.rgb {
        out.insert("color".into(), json!({"r": r, "g": g, "b": b}));
    }
    Value::Object(out).to_string()
}

pub(crate) fn color_mode(mode: ColorMode) -> &'static str {
    match mode {
        ColorMode::Onoff => "onoff",
        ColorMode::Brightness => "brightness",
        ColorMode::ColorTemp => "color_temp",
        ColorMode::Rgb => "rgb",
    }
}

#[cfg(test)]
mod tests {
    use bshb_ha::{CoverState, EventValue, HvacAction, HvacMode, entities};

    use super::*;

    fn entity(platform: Platform) -> EntityDescription {
        let device = serde_json::json!({"id": "d", "deviceModel": "PLUG_COMPACT", "deviceServiceIds": ["PowerSwitch"]});
        let mut e = entities(&device, &[]).remove(0);
        e.platform = platform;
        e
    }

    fn retained(platform: Platform, value: &HaValue) -> String {
        match payload(&entity(platform), value) {
            StatePayload::Retained(s) => s,
            other => panic!("not retained: {other:?}"),
        }
    }

    #[test]
    fn plain_values() {
        assert_eq!(retained(Platform::Switch, &HaValue::Bool(true)), "ON");
        assert_eq!(
            retained(Platform::BinarySensor, &HaValue::Bool(false)),
            "OFF"
        );
        assert_eq!(retained(Platform::Sensor, &HaValue::Number(21.5)), "21.5");
        assert_eq!(retained(Platform::Sensor, &HaValue::Number(3.0)), "3");
        assert_eq!(retained(Platform::Sensor, &HaValue::Number(21.5)), "21.5");
        assert_eq!(
            retained(Platform::Sensor, &HaValue::Number(f64::NAN)),
            "None"
        );
        assert_eq!(
            retained(Platform::Select, &HaValue::Text("normal".into())),
            "normal"
        );
        assert_eq!(retained(Platform::Number, &HaValue::Unknown), "None");
        assert_eq!(
            payload(&entity(Platform::Button), &HaValue::Unknown),
            StatePayload::Stateless
        );
    }

    #[test]
    fn climate_state() {
        let v = HaValue::Climate(ClimateValue {
            current_temperature: Some(20.5),
            target_temperature: Some(21.0),
            hvac_mode: Some(HvacMode::Auto),
            hvac_action: Some(HvacAction::Heating),
            preset_mode: Some("none".into()),
        });
        let s: Value = serde_json::from_str(&retained(Platform::Climate, &v)).unwrap();
        assert_eq!(
            s,
            json!({"current_temperature": 20.5, "target_temperature": 21.0, "hvac_mode": "auto",
                   "hvac_action": "heating", "preset_mode": "none"})
        );
        let s: Value =
            serde_json::from_str(&retained(Platform::Climate, &HaValue::Unknown)).unwrap();
        assert_eq!(s["hvac_mode"], Value::Null);
    }

    #[test]
    fn cover_and_alarm_state() {
        let v = HaValue::Cover(CoverValue {
            position: Some(40),
            state: Some(CoverState::Opening),
        });
        assert_eq!(
            retained(Platform::Cover, &v),
            r#"{"position":40,"state":"opening"}"#
        );
        assert_eq!(
            retained(Platform::Cover, &HaValue::Unknown),
            r#"{"position":null,"state":null}"#
        );
        assert_eq!(
            retained(
                Platform::AlarmControlPanel,
                &HaValue::Alarm(AlarmState::ArmedCustomBypass)
            ),
            "armed_custom_bypass"
        );
        assert_eq!(
            retained(Platform::AlarmControlPanel, &HaValue::Unknown),
            "None"
        );
    }

    #[test]
    fn light_state() {
        let v = HaValue::Light(LightValue {
            on: Some(true),
            brightness: Some(128),
            color_mode: Some(ColorMode::Rgb),
            color_temp_kelvin: Some(2700),
            rgb: Some([255, 0, 16]),
        });
        let s: Value = serde_json::from_str(&retained(Platform::Light, &v)).unwrap();
        assert_eq!(
            s,
            json!({"state": "ON", "brightness": 128, "color_mode": "rgb", "color_temp": 2700,
                   "color": {"r": 255, "g": 0, "b": 16}})
        );
        assert_eq!(
            retained(Platform::Light, &HaValue::Unknown),
            r#"{"state":null}"#
        );
    }

    #[test]
    fn events() {
        let v = HaValue::Event(EventValue {
            event_type: "upper_button_press_short".into(),
            id: "2026-01-01T00:00:00Z".into(),
        });
        assert_eq!(
            payload(&entity(Platform::Event), &v),
            StatePayload::Event(Some(EventPayload {
                id: "2026-01-01T00:00:00Z".into(),
                payload: r#"{"event_type":"upper_button_press_short"}"#.into()
            }))
        );
        assert_eq!(
            payload(&entity(Platform::Event), &HaValue::Unknown),
            StatePayload::Event(None)
        );
    }
}
