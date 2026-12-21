//! Rust identifiers for schema names.

use std::collections::BTreeSet;

use heck::{ToShoutySnakeCase, ToSnakeCase, ToUpperCamelCase};

/// Rust keywords (2024 edition, strict and reserved).
const KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "true", "try", "type",
    "typeof", "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// Keywords that cannot be raw identifiers.
const NOT_RAW: &[&str] = &["crate", "self", "Self", "super"];

/// Field names the generated structs use themselves.
const RESERVED_FIELDS: &[&str] = &["extra"];

/// Variant names the generated enums use themselves.
const RESERVED_VARIANTS: &[&str] = &["Unknown", "Self"];

/// `UpperCamelCase` name for a schema type, service or device model.
pub(crate) fn type_name(raw: &str) -> String {
    let name = raw.to_upper_camel_case();
    if name.is_empty() {
        "Unnamed".to_owned()
    } else if name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("T{name}")
    } else {
        name
    }
}

/// Enum variant for a wire value.
pub(crate) fn variant_name(raw: &str) -> String {
    let name = raw.to_upper_camel_case();
    if name.is_empty() {
        "Empty".to_owned()
    } else if name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("V{name}")
    } else if RESERVED_VARIANTS.contains(&name.as_str()) {
        format!("{name}Value")
    } else {
        name
    }
}

/// `snake_case` struct field for a wire field (surrounding whitespace ignored).
pub(crate) fn field_name(raw: &str) -> String {
    let name = raw.trim().to_snake_case();
    if name.is_empty() {
        "field".to_owned()
    } else if name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("f_{name}")
    } else if NOT_RAW.contains(&name.as_str()) || RESERVED_FIELDS.contains(&name.as_str()) {
        format!("{name}_")
    } else if KEYWORDS.contains(&name.as_str()) {
        format!("r#{name}")
    } else {
        name
    }
}

/// `SHOUTY_SNAKE_CASE` constant name.
pub(crate) fn const_name(raw: &str) -> String {
    raw.trim().to_shouty_snake_case()
}

/// Builder method for a struct field.
pub(crate) fn builder_name(field: &str) -> String {
    format!("with_{}", field.trim_start_matches("r#"))
}

/// Names taken in one namespace (a module, a struct, an enum).
#[derive(Debug, Default)]
pub(crate) struct Names {
    taken: BTreeSet<String>,
}

impl Names {
    /// Claims `wanted` for a type or variant; on a collision tries `<wanted>Value`, then
    /// `<wanted>2`, `<wanted>3`, ...
    pub(crate) fn claim(&mut self, wanted: &str) -> String {
        let candidates = std::iter::once(wanted.to_owned())
            .chain(std::iter::once(format!("{wanted}Value")))
            .chain((2..).map(|n| format!("{wanted}{n}")));
        self.claim_first(candidates)
    }

    /// Claims `wanted` for a struct field; on a collision tries `<wanted>_2`, `<wanted>_3`, ...
    pub(crate) fn claim_field(&mut self, wanted: &str) -> String {
        let base = wanted.trim_start_matches("r#").to_owned();
        let candidates =
            std::iter::once(wanted.to_owned()).chain((2..).map(|n| format!("{base}_{n}")));
        self.claim_first(candidates)
    }

    fn claim_first(&mut self, mut candidates: impl Iterator<Item = String>) -> String {
        // The candidate sequences are infinite, so `find` always succeeds.
        candidates
            .find(|name| self.taken.insert(name.clone()))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_names_are_upper_camel() {
        assert_eq!(type_name("airQualityLevelState"), "AirQualityLevelState");
        assert_eq!(type_name("smoke:SystemState"), "SmokeSystemState");
        assert_eq!(type_name("device-discovery"), "DeviceDiscovery");
        assert_eq!(type_name("HSBColorActuator"), "HsbColorActuator");
        assert_eq!(type_name("2fa"), "T2fa");
        assert_eq!(type_name(""), "Unnamed");
    }

    #[test]
    fn variant_names_avoid_the_fallback_and_keywords() {
        assert_eq!(variant_name("IDLE_OFF"), "IdleOff");
        assert_eq!(variant_name("CAMERA_360"), "Camera360");
        assert_eq!(variant_name("UNKNOWN"), "UnknownValue");
        assert_eq!(variant_name("SELF"), "SelfValue");
        assert_eq!(variant_name("2_4_GHZ"), "V24Ghz");
        assert_eq!(variant_name("pairingStarted"), "PairingStarted");
        assert_eq!(variant_name(""), "Empty");
    }

    #[test]
    fn field_names_are_snake_case_and_escaped() {
        assert_eq!(field_name("setpointTemperature"), "setpoint_temperature");
        assert_eq!(
            field_name(" instantOfLastImpulse"),
            "instant_of_last_impulse"
        );
        assert_eq!(field_name("type"), "r#type");
        assert_eq!(field_name("self"), "self_");
        assert_eq!(field_name("extra"), "extra_");
        assert_eq!(field_name("24h"), "f_24h");
        assert_eq!(field_name(""), "field");
    }

    #[test]
    fn const_names_are_shouty() {
        assert_eq!(const_name("startAwayMode"), "START_AWAY_MODE");
        assert_eq!(const_name("HSBColorActuator"), "HSB_COLOR_ACTUATOR");
    }

    #[test]
    fn allocator_resolves_collisions() {
        let mut names = Names::default();
        assert_eq!(names.claim("AlarmState"), "AlarmState");
        assert_eq!(names.claim("AlarmState"), "AlarmStateValue");
        assert_eq!(names.claim("AlarmState"), "AlarmState2");
    }

    #[test]
    fn field_allocator_resolves_collisions() {
        let mut names = Names::default();
        assert_eq!(names.claim_field("a"), "a");
        assert_eq!(names.claim_field("a"), "a_2");
        assert_eq!(names.claim_field("r#type"), "r#type");
        assert_eq!(names.claim_field("r#type"), "type_2");
    }

    #[test]
    fn builder_names_drop_raw_prefix() {
        assert_eq!(builder_name("r#type"), "with_type");
        assert_eq!(builder_name("value"), "with_value");
    }
}
