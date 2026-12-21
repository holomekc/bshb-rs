//! Device automation triggers for key presses (keypads, universal switches).

use serde::{Deserialize, Serialize};

use crate::entities::option_key;
use crate::event::{KEYPAD, KEYPAD_ROLE};
use crate::model::{EntityDescription, Features};
use crate::schema;

/// One Home Assistant device trigger, fired when the entity's event has `event_type`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceTrigger {
    /// `button_short_press` or `button_long_press`.
    pub trigger_type: String,
    /// The key, e.g. `upper_left_button`.
    pub subtype: String,
    /// Event type of the keypad event entity that fires the trigger.
    pub event_type: String,
}

/// Device triggers of a keypad event entity (one per key and press type); empty for other
/// entities.
pub fn device_triggers(entity: &EntityDescription) -> Vec<DeviceTrigger> {
    if entity.service_id != KEYPAD || entity.role != KEYPAD_ROLE {
        return Vec::new();
    }
    let Features::Event { event_types } = &entity.features else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for key in schema::enum_values(KEYPAD, "keyName") {
        for press in schema::enum_values(KEYPAD, "eventType") {
            let subtype = option_key(key);
            let press = option_key(press);
            let event_type = format!("{subtype}_{press}");
            if !event_types.contains(&event_type) {
                continue;
            }
            let trigger_type = match press.as_str() {
                "press_short" => "button_short_press",
                "press_long" => "button_long_press",
                _ => continue,
            };
            out.push(DeviceTrigger {
                trigger_type: trigger_type.to_owned(),
                subtype,
                event_type,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::entities::entities;

    #[test]
    fn keypad_triggers() {
        let device = json!({"id": "d", "deviceModel": "SWITCH2", "deviceServiceIds": ["Keypad"]});
        let keypad = entities(&device, &[])
            .into_iter()
            .find(|e| e.role == KEYPAD_ROLE)
            .expect("keypad");
        let triggers = device_triggers(&keypad);
        assert_eq!(triggers.len(), 12);
        assert!(triggers.contains(&DeviceTrigger {
            trigger_type: "button_long_press".into(),
            subtype: "upper_left_button".into(),
            event_type: "upper_left_button_press_long".into(),
        }));
        let mut other = keypad.clone();
        other.service_id = "LatestMotion".into();
        assert!(device_triggers(&other).is_empty());
    }
}
