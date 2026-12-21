//! Language-independent entity ids.
//!
//! Home Assistant makes the entity id of a new entity from its device name and its entity
//! name in Home Assistant's own language (German entity ids in a German Home Assistant).
//! The integration and the MQTT bridge suggest English ids instead, so automations and
//! templates read the same everywhere: `<domain>.<object id>`, the object id being the slug
//! of the device name and the English entity name. Home Assistant keeps the ids of entities
//! it registered before.

use crate::device::HaDevice;
use crate::model::{EntityDescription, Platform};
use crate::translations::{Language, entity_name};

/// Object id of a new entity of `device`: slug of the device name and the English entity
/// name; the slug of the device name alone for the main feature of the device
/// (`use_device_name`).
///
/// The English entity name follows the integration's naming: translated name, else the
/// dynamic name (scenarios), else the English device class name. `None` when there is no
/// English name or no slug (e.g. characters of non-Latin scripts): Home Assistant decides
/// then.
pub fn object_id(entity: &EntityDescription, device: &HaDevice) -> Option<String> {
    if entity.use_device_name {
        return slug(&device.name);
    }
    slug(&format!("{} {}", device.name, english_name(entity)?))
}

fn english_name(entity: &EntityDescription) -> Option<String> {
    if let Some(key) = &entity.translation_key {
        return entity_name(entity.platform, key, Language::En).map(str::to_owned);
    }
    if let Some(name) = &entity.name {
        return Some(name.clone());
    }
    device_class_name(entity.platform, entity.device_class.as_deref()?)
}

/// Home Assistant's English name of a device class on `platform`; `None` where Home
/// Assistant does not name entities after their device class.
fn device_class_name(platform: Platform, class: &str) -> Option<String> {
    let names = matches!(
        platform,
        Platform::Sensor
            | Platform::BinarySensor
            | Platform::Button
            | Platform::Number
            | Platform::Update
            | Platform::Event
    );
    if !names || (platform == Platform::Sensor && class == "enum") {
        return None;
    }
    // Names that are not the device class with spaces (`carbon_dioxide` → `Carbon dioxide`).
    let name = match (platform, class) {
        (Platform::BinarySensor, "battery_charging") => "charging",
        (_, "aqi") => "air quality index",
        (_, "energy_distance") => "energy per distance",
        (_, "energy_storage") => "stored energy",
        (_, "monetary") => "monetary balance",
        (_, "pm25") => "pm2.5",
        (_, "volume_storage") => "stored volume",
        _ => class,
    };
    Some(name.to_owned())
}

/// Home Assistant's `slugify` for Latin text: transliterated (`ü` → `u`, `ß` → `ss`),
/// lowercase, digits keep thousands commas out (`1,5` → `15`), every other run of
/// characters becomes `_`, trimmed. `None` when the text has letters or digits outside the
/// transliterated range or nothing is left.
pub(crate) fn slug(text: &str) -> Option<String> {
    let mut ascii = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            ascii.push(c);
        } else if let Some(t) = transliterate(c) {
            ascii.push_str(t);
        } else if c.is_alphanumeric() {
            return None;
        } else {
            ascii.push(' ');
        }
    }
    let chars: Vec<char> = ascii.chars().collect();
    let mut out = String::with_capacity(chars.len());
    let mut gap = false;
    for (i, &c) in chars.iter().enumerate() {
        let between_digits = c == ','
            && i > 0
            && chars[i - 1].is_ascii_digit()
            && chars.get(i + 1).is_some_and(char::is_ascii_digit);
        if between_digits {
            continue;
        }
        if c.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('_');
            }
            gap = false;
            out.push(c.to_ascii_lowercase());
        } else {
            gap = true;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// ASCII of Latin-1 and Latin Extended-A characters, lowercase (the slug is lowercase).
fn transliterate(c: char) -> Option<&'static str> {
    const LATIN_1: [&str; 64] = [
        "a", "a", "a", "a", "a", "a", "ae", "c", "e", "e", "e", "e", "i", "i", "i", "i", // C0
        "d", "n", "o", "o", "o", "o", "o", "x", "o", "u", "u", "u", "u", "y", "th",
        "ss", // D0
        "a", "a", "a", "a", "a", "a", "ae", "c", "e", "e", "e", "e", "i", "i", "i", "i", // E0
        "d", "n", "o", "o", "o", "o", "o", " ", "o", "u", "u", "u", "u", "y", "th", "y", // F0
    ];
    const LATIN_EXTENDED_A: [&str; 128] = [
        "a", "a", "a", "a", "a", "a", "c", "c", "c", "c", "c", "c", "c", "c", "d", "d", // 100
        "d", "d", "e", "e", "e", "e", "e", "e", "e", "e", "e", "e", "g", "g", "g", "g", // 110
        "g", "g", "g", "g", "h", "h", "h", "h", "i", "i", "i", "i", "i", "i", "i", "i", // 120
        "i", "i", "ij", "ij", "j", "j", "k", "k", "k", "l", "l", "l", "l", "l", "l",
        "l", // 130
        "l", "l", "l", "n", "n", "n", "n", "n", "n", "n", "ng", "ng", "o", "o", "o",
        "o", // 140
        "o", "o", "oe", "oe", "r", "r", "r", "r", "r", "r", "s", "s", "s", "s", "s",
        "s", // 150
        "s", "s", "t", "t", "t", "t", "t", "t", "u", "u", "u", "u", "u", "u", "u", "u", // 160
        "u", "u", "u", "u", "w", "w", "y", "y", "y", "z", "z", "z", "z", "z", "z", "s", // 170
    ];
    let code = u32::from(c);
    let index = |start: u32| usize::try_from(code - start).ok();
    match code {
        0xC0..=0xFF => LATIN_1.get(index(0xC0)?).copied(),
        0x100..=0x17F => LATIN_EXTENDED_A.get(index(0x100)?).copied(),
        _ => match c {
            '\u{AA}' => Some("a"),
            '\u{B2}' => Some("2"),
            '\u{B3}' => Some("3"),
            '\u{B5}' => Some("m"),
            '\u{B9}' => Some("1"),
            '\u{BA}' => Some("o"),
            '\u{BC}' => Some("1 4"),
            '\u{BD}' => Some("1 2"),
            '\u{BE}' => Some("3 4"),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::controller_device;
    use crate::entities::base;

    /// Expected values are Home Assistant's `slugify` output for the same text.
    #[test]
    fn slug_matches_home_assistant() {
        for (text, expected) in [
            ("Heizkörper Wohnzimmer", "heizkorper_wohnzimmer"),
            ("Kid's room", "kid_s_room"),
            ("Straße 1,5 m", "strasse_15_m"),
            ("Ærø Øst Þór", "aero_ost_thor"),
            ("  --Smart Home Controller--  ", "smart_home_controller"),
            ("PM2.5", "pm2_5"),
            ("\u{132}ssel \u{152}uvre \u{14a}", "ijssel_oeuvre_ng"),
            ("µ² ½ × ÷ ª", "m2_1_2_x_a"),
            ("Café-Bar__Küche", "cafe_bar_kuche"),
            ("Ünterführung Äpfel Öl", "unterfuhrung_apfel_ol"),
            ("a.b/c", "a_b_c"),
            ("1,5,7 a,b 2, 3", "157_a_b_2_3"),
            ("\u{17f} \u{138} Ð \u{111} ð", "s_k_d_d_d"),
        ] {
            assert_eq!(slug(text).as_deref(), Some(expected), "{text}");
        }
        assert_eq!(slug("日本"), None);
        assert_eq!(slug(" - "), None);
    }

    fn device(name: &str) -> HaDevice {
        let mut d = controller_device("c", None);
        name.clone_into(&mut d.name);
        d
    }

    fn id(entity: &EntityDescription, device_name: &str) -> Option<String> {
        object_id(entity, &device(device_name))
    }

    #[test]
    fn english_translated_name() {
        let mut e = base("d", "ChildLock", "child_lock", Platform::Switch);
        e.translation_key = Some("child_lock".into());
        assert_eq!(
            id(&e, "Heizkörper Bad").as_deref(),
            Some("heizkorper_bad_child_lock")
        );
        e.translation_key = Some("no_such_key".into());
        assert_eq!(id(&e, "Bad"), None);
    }

    #[test]
    fn main_feature_is_the_device_name() {
        let mut e = base("d", "RoomClimateControl", "climate", Platform::Climate);
        e.use_device_name = true;
        e.translation_key = Some("child_lock".into());
        assert_eq!(id(&e, "Wohnzimmer").as_deref(), Some("wohnzimmer"));
    }

    #[test]
    fn dynamic_name() {
        let mut e = base("c", "scenario:1", "scenario", Platform::Button);
        e.name = Some("Gute Nacht".into());
        assert_eq!(
            id(&e, "Smart Home Controller").as_deref(),
            Some("smart_home_controller_gute_nacht")
        );
    }

    #[test]
    fn device_class_names() {
        let named = |platform, class: &str| {
            let mut e = base("d", "S", "r", platform);
            e.device_class = Some(class.into());
            id(&e, "Flur")
        };
        assert_eq!(
            named(Platform::BinarySensor, "window").as_deref(),
            Some("flur_window")
        );
        assert_eq!(
            named(Platform::Sensor, "carbon_dioxide").as_deref(),
            Some("flur_carbon_dioxide")
        );
        assert_eq!(
            named(Platform::Sensor, "pm25").as_deref(),
            Some("flur_pm2_5")
        );
        assert_eq!(
            named(Platform::BinarySensor, "battery_charging").as_deref(),
            Some("flur_charging")
        );
        assert_eq!(
            named(Platform::Update, "firmware").as_deref(),
            Some("flur_firmware")
        );
        assert_eq!(
            named(Platform::Event, "motion").as_deref(),
            Some("flur_motion")
        );
        assert_eq!(
            named(Platform::Button, "restart").as_deref(),
            Some("flur_restart")
        );
        assert_eq!(
            named(Platform::Number, "temperature").as_deref(),
            Some("flur_temperature")
        );
        // Home Assistant does not name these after their device class.
        assert_eq!(named(Platform::Sensor, "enum"), None);
        assert_eq!(named(Platform::Switch, "outlet"), None);
        assert_eq!(id(&base("d", "S", "r", Platform::Sensor), "Flur"), None);
    }

    #[test]
    fn no_slug_without_latin_device_name() {
        let mut e = base("d", "ChildLock", "child_lock", Platform::Switch);
        e.translation_key = Some("child_lock".into());
        assert_eq!(id(&e, "日本"), None);
    }
}
