//! Entity names and enum state labels from `translations/{en,de}.json`.
//!
//! Home Assistant integrations translate entities through `translation_key`. Consumers that
//! cannot (e.g. MQTT discovery) look the texts up here.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::model::{EntityDescription, Platform};

const EN: &str = include_str!("../translations/en.json");
const DE: &str = include_str!("../translations/de.json");

/// Language of the bundled translations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    De,
}

impl Language {
    /// Language code, e.g. `en`.
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
        }
    }
}

impl std::str::FromStr for Language {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "en" => Ok(Self::En),
            "de" => Ok(Self::De),
            other => Err(format!(
                "unsupported language {other:?} (expected en or de)"
            )),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct File {
    #[serde(default)]
    entity: BTreeMap<String, BTreeMap<String, Entry>>,
}

#[derive(Debug, Default, Deserialize)]
struct Entry {
    name: Option<String>,
    #[serde(default)]
    state: BTreeMap<String, String>,
}

/// The parsed translations of `language`. An unparsable file yields no texts instead of a
/// panic; the unit tests guarantee that the bundled files parse.
fn file(language: Language) -> &'static File {
    static EN_FILE: OnceLock<File> = OnceLock::new();
    static DE_FILE: OnceLock<File> = OnceLock::new();
    let (cell, json) = match language {
        Language::En => (&EN_FILE, EN),
        Language::De => (&DE_FILE, DE),
    };
    cell.get_or_init(|| serde_json::from_str(json).unwrap_or_default())
}

fn entry(platform: Platform, key: &str, language: Language) -> Option<&'static Entry> {
    file(language).entity.get(platform.as_str())?.get(key)
}

/// Translated name of the translation key `key` of a `platform` entity.
pub fn entity_name(platform: Platform, key: &str, language: Language) -> Option<&'static str> {
    entry(platform, key, language)?.name.as_deref()
}

/// Translated label of the enum state (sensor or select option) `state` of the translation
/// key `key`.
pub fn state_label(
    platform: Platform,
    key: &str,
    state: &str,
    language: Language,
) -> Option<&'static str> {
    entry(platform, key, language)?
        .state
        .get(state)
        .map(String::as_str)
}

/// Display name of an entity for consumers without `translation_key` support, following
/// [`EntityDescription`]'s naming rules: `None` when the entity is named after its device
/// (`use_device_name`) or when Home Assistant derives the name from the device class;
/// otherwise the dynamic name or the translated name.
///
/// When neither applies, the role is turned into a readable name (`valve_position` →
/// `Valve position`).
pub fn display_name(entity: &EntityDescription, language: Language) -> Option<String> {
    if entity.use_device_name {
        return None;
    }
    if let Some(name) = &entity.name {
        return Some(name.clone());
    }
    if let Some(key) = &entity.translation_key {
        if let Some(name) = entity_name(entity.platform, key, language)
            .or_else(|| entity_name(entity.platform, key, Language::En))
        {
            return Some(name.to_owned());
        }
    } else if entity.device_class.is_some() && names_from_device_class(entity.platform) {
        return None;
    }
    Some(humanize(&entity.role))
}

/// Platforms whose unnamed entities Home Assistant names after their device class.
fn names_from_device_class(platform: Platform) -> bool {
    matches!(
        platform,
        Platform::Sensor | Platform::BinarySensor | Platform::Button | Platform::Number
    )
}

fn humanize(role: &str) -> String {
    let mut out = String::with_capacity(role.len());
    for (i, c) in role.chars().enumerate() {
        match (i, c) {
            (0, c) => out.extend(c.to_uppercase()),
            (_, '_') => out.push(' '),
            (_, c) => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::base;

    #[test]
    fn bundled_files_parse() {
        for json in [EN, DE] {
            let parsed: Result<File, _> = serde_json::from_str(json);
            assert!(!parsed.expect("parses").entity.is_empty());
        }
    }

    #[test]
    fn names_and_state_labels() {
        assert_eq!(
            entity_name(Platform::Number, "temperature_offset", Language::En),
            Some("Temperature offset")
        );
        assert_eq!(
            entity_name(Platform::Number, "temperature_offset", Language::De),
            Some("Temperatur-Offset")
        );
        assert_eq!(entity_name(Platform::Number, "missing", Language::En), None);
        assert_eq!(
            state_label(Platform::Sensor, "air_quality", "good", Language::En),
            Some("Good")
        );
        assert_eq!(
            state_label(Platform::Sensor, "air_quality", "nope", Language::En),
            None
        );
        assert_eq!("DE".parse(), Ok(Language::De));
        assert!("fr".parse::<Language>().is_err());
        assert_eq!(Language::default().code(), "en");
    }

    #[test]
    fn display_names() {
        let mut e = base(
            "d",
            "TemperatureOffset",
            "temperature_offset",
            Platform::Number,
        );
        e.translation_key = Some("temperature_offset".into());
        assert_eq!(
            display_name(&e, Language::En).as_deref(),
            Some("Temperature offset")
        );
        e.use_device_name = true;
        assert_eq!(display_name(&e, Language::En), None);

        let mut t = base("d", "TemperatureLevel", "temperature", Platform::Sensor);
        t.device_class = Some("temperature".into());
        assert_eq!(display_name(&t, Language::En), None);

        let mut motion = base("d", "LatestMotion", "motion", Platform::Event);
        motion.device_class = Some("motion".into());
        assert_eq!(
            display_name(&motion, Language::En).as_deref(),
            Some("Motion")
        );

        let mut scenario = base("c", "scenario:1", "scenario", Platform::Button);
        scenario.name = Some("Good night".into());
        assert_eq!(
            display_name(&scenario, Language::De).as_deref(),
            Some("Good night")
        );

        let mut unknown_key = base("d", "X", "valve_position", Platform::Sensor);
        unknown_key.translation_key = Some("no_such_key".into());
        assert_eq!(
            display_name(&unknown_key, Language::En).as_deref(),
            Some("Valve position")
        );
    }
}
