//! Event entities: key presses (`Keypad`) and motion (`LatestMotion`).

use serde_json::Value;

use crate::entities::{Ctx, base, option_key};
use crate::model::{EntityDescription, EventValue, Features, HaValue, Platform};
use crate::schema;
use crate::states::ServiceStates;

pub(crate) const KEYPAD: &str = "Keypad";
pub(crate) const KEYPAD_ROLE: &str = "button";
pub(crate) const MOTION: &str = "LatestMotion";
pub(crate) const MOTION_ROLE: &str = "motion";
const MOTION_EVENT: &str = "motion";

/// One event entity per device; event types are `<key>_<press>` for every key name and press
/// type of the schema, e.g. `upper_button_press_short`.
pub(crate) fn describe_keypad(ctx: &Ctx) -> EntityDescription {
    let mut e = base(ctx.device_id, KEYPAD, KEYPAD_ROLE, Platform::Event);
    e.translation_key = Some(KEYPAD_ROLE.to_owned());
    e.device_class = Some("button".to_owned());
    let mut event_types = Vec::new();
    for key in schema::enum_values(KEYPAD, "keyName") {
        for press in schema::enum_values(KEYPAD, "eventType") {
            event_types.push(event_type(key, press));
        }
    }
    e.features = Features::Event { event_types };
    e
}

pub(crate) fn describe_motion(ctx: &Ctx) -> EntityDescription {
    let mut e = base(ctx.device_id, MOTION, MOTION_ROLE, Platform::Event);
    e.device_class = Some("motion".to_owned());
    e.features = Features::Event {
        event_types: vec![MOTION_EVENT.to_owned()],
    };
    e
}

fn event_type(key: &str, press: &str) -> String {
    format!("{}_{}", option_key(key), option_key(press))
}

pub(crate) fn keypad_value(entity: &EntityDescription, states: &ServiceStates) -> HaValue {
    let (Some(key), Some(press)) = (
        states.text(KEYPAD, "keyName"),
        states.text(KEYPAD, "eventType"),
    ) else {
        return HaValue::Unknown;
    };
    let event_type = event_type(key, press);
    let known = matches!(&entity.features, Features::Event { event_types } if event_types.contains(&event_type));
    let id = states.field(KEYPAD, "eventTimestamp").map(|t| match t {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    });
    match (known, id) {
        (true, Some(id)) => HaValue::Event(EventValue { event_type, id }),
        _ => HaValue::Unknown,
    }
}

pub(crate) fn motion_value(states: &ServiceStates) -> HaValue {
    states
        .text(MOTION, "latestMotionDetected")
        .map_or(HaValue::Unknown, |t| {
            HaValue::Event(EventValue {
                event_type: MOTION_EVENT.to_owned(),
                id: t.to_owned(),
            })
        })
}
