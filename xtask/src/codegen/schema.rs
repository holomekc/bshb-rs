//! The parts of `crates/bshb-ha/schema.json` the generator reads.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The schema (`crates/bshb-ha/schema.json`).
#[derive(Debug, Deserialize)]
pub(crate) struct Schema {
    /// Device model → services it is expected to offer.
    pub(crate) devices: BTreeMap<String, DeviceModel>,
    /// Service id → service description.
    pub(crate) services: BTreeMap<String, Service>,
    /// `@type` → description of other controller objects.
    pub(crate) types: BTreeMap<String, TypeDef>,
}

/// A device model.
#[derive(Debug, Deserialize)]
pub(crate) struct DeviceModel {
    /// Services the model is expected to offer.
    pub(crate) services: Vec<String>,
}

/// A device service.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Service {
    /// `@type` of the state, if known.
    pub(crate) state_type: Option<String>,
    /// Whether the state accepts a `PUT`.
    pub(crate) writable: bool,
    /// State fields by wire name.
    pub(crate) fields: BTreeMap<String, Field>,
    /// Operation names.
    pub(crate) operations: Vec<String>,
}

/// Another `@type` object.
#[derive(Debug, Deserialize)]
pub(crate) struct TypeDef {
    /// Fields by wire name.
    pub(crate) fields: BTreeMap<String, Field>,
}

/// A field of a state or type.
#[derive(Debug, Deserialize)]
pub(crate) struct Field {
    /// JSON shape.
    #[serde(rename = "type")]
    pub(crate) kind: Kind,
    /// Access mode.
    pub(crate) access: Option<Access>,
    /// Known values of an enum (also given for some plain strings).
    #[serde(rename = "enum")]
    pub(crate) values: Option<Vec<String>>,
}

impl Field {
    /// Enum values, if the field is an enum or a string with known values.
    pub(crate) fn enum_values(&self) -> Option<&[String]> {
        match (&self.kind, self.values.as_deref()) {
            (Kind::Enum | Kind::String, Some(values)) if !values.is_empty() => Some(values),
            _ => None,
        }
    }
}

/// JSON shape of a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    String,
    Integer,
    Number,
    Boolean,
    Enum,
    Object,
    Array,
}

/// Access mode of a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(crate) enum Access {
    #[serde(rename = "r")]
    Read,
    #[serde(rename = "rw")]
    ReadWrite,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_workspace_schema() {
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/bshb-ha/schema.json"),
        )
        .unwrap();
        let schema: Schema = serde_json::from_str(&text).unwrap();
        assert!(schema.services.contains_key("PowerSwitch"));
        assert!(schema.types.contains_key("room"));
        assert!(schema.devices.contains_key("TRV"));
    }

    #[test]
    fn strings_with_values_are_enums() {
        let field: Field =
            serde_json::from_str(r#"{"type":"string","access":"r","enum":["A"]}"#).unwrap();
        assert_eq!(field.enum_values(), Some(&["A".to_owned()][..]));
        let field: Field =
            serde_json::from_str(r#"{"type":"enum","access":null,"enum":[]}"#).unwrap();
        assert_eq!(field.enum_values(), None);
    }

    #[test]
    fn rejects_unknown_kinds() {
        assert!(serde_json::from_str::<Field>(r#"{"type":"date","access":null}"#).is_err());
    }
}
