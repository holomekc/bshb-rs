//! Access to the embedded API schema (`schema/schema.json`).
//!
//! The mapping never hard-codes API facts such as enum values, writable fields or state
//! `@type`s: they are looked up here. The schema is parsed once on first use.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

const SCHEMA_JSON: &str = include_str!("../../../schema/schema.json");

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Schema {
    #[cfg(test)]
    #[serde(default)]
    pub(crate) devices: BTreeMap<String, DeviceSchema>,
    #[serde(default)]
    pub(crate) services: BTreeMap<String, ServiceSchema>,
    /// Other `@type` objects (controller resources such as `automationRule`).
    #[serde(default)]
    pub(crate) types: BTreeMap<String, TypeSchema>,
    #[cfg(test)]
    #[serde(default)]
    pub(crate) endpoints: Vec<String>,
}

#[cfg(test)]
#[derive(Debug, Default, Deserialize)]
pub(crate) struct DeviceSchema {
    #[serde(default)]
    pub(crate) services: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ServiceSchema {
    #[serde(rename = "stateType")]
    pub(crate) state_type: Option<String>,
    #[serde(default)]
    pub(crate) writable: bool,
    #[serde(default)]
    pub(crate) fields: BTreeMap<String, FieldSchema>,
    #[serde(default)]
    pub(crate) operations: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct TypeSchema {
    #[serde(default)]
    pub(crate) fields: BTreeMap<String, FieldSchema>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct FieldSchema {
    #[serde(rename = "type")]
    pub(crate) kind: Option<String>,
    pub(crate) access: Option<String>,
    #[serde(rename = "enum")]
    pub(crate) values: Option<Vec<String>>,
}

/// The parsed schema. An unparsable schema yields an empty one (no entities, no commands)
/// instead of a panic; the unit tests guarantee that the embedded schema parses.
pub(crate) fn schema() -> &'static Schema {
    static SCHEMA: OnceLock<Schema> = OnceLock::new();
    SCHEMA.get_or_init(|| serde_json::from_str(SCHEMA_JSON).unwrap_or_default())
}

pub(crate) fn service(service_id: &str) -> Option<&'static ServiceSchema> {
    schema().services.get(service_id)
}

pub(crate) fn field(service_id: &str, field: &str) -> Option<&'static FieldSchema> {
    service(service_id).and_then(|s| s.fields.get(field))
}

/// Raw enum values of a field, in schema order (empty if the field is no enum).
pub(crate) fn enum_values(service_id: &str, field_name: &str) -> &'static [String] {
    field(service_id, field_name)
        .and_then(|f| f.values.as_deref())
        .unwrap_or(&[])
}

/// Known schema gap: fields the controller accepts in `PUT …/state` although the schema marks
/// them read-only (switching the presence simulation on and off).
const WRITABLE_DESPITE_SCHEMA: &[(&str, &str)] = &[("PresenceSimulationConfiguration", "enabled")];

/// A field can be written with `PUT …/state` when its service is writable, the service has a
/// state `@type` and the field is not explicitly read-only (`access: "r"`). Unknown access
/// (`null`) of a writable service counts as writable. [`WRITABLE_DESPITE_SCHEMA`] only needs
/// the field and the state `@type`.
pub(crate) fn is_writable(service_id: &str, field_name: &str) -> bool {
    let Some(service) = service(service_id) else {
        return false;
    };
    if WRITABLE_DESPITE_SCHEMA.contains(&(service_id, field_name)) {
        return service.state_type.is_some() && service.fields.contains_key(field_name);
    }
    service.writable
        && service.state_type.is_some()
        && service
            .fields
            .get(field_name)
            .is_some_and(|f| f.access.as_deref() != Some("r"))
}

pub(crate) fn is_integer(service_id: &str, field_name: &str) -> bool {
    field(service_id, field_name).is_some_and(|f| f.kind.as_deref() == Some("integer"))
}

pub(crate) fn state_type(service_id: &str) -> Option<&'static str> {
    service(service_id).and_then(|s| s.state_type.as_deref())
}

/// Raw enum values of a field of the `@type` object `type_name` (empty if none).
pub(crate) fn type_enum_values(type_name: &str, field_name: &str) -> &'static [String] {
    schema()
        .types
        .get(type_name)
        .and_then(|t| t.fields.get(field_name))
        .and_then(|f| f.values.as_deref())
        .unwrap_or(&[])
}

/// A field of the `@type` object `type_name` may be written when it exists and is not
/// explicitly read-only.
pub(crate) fn is_type_field_writable(type_name: &str, field_name: &str) -> bool {
    schema()
        .types
        .get(type_name)
        .and_then(|t| t.fields.get(field_name))
        .is_some_and(|f| f.access.as_deref() != Some("r"))
}

pub(crate) fn has_operation(service_id: &str, operation: &str) -> bool {
    service(service_id).is_some_and(|s| s.operations.iter().any(|o| o == operation))
}

#[cfg(test)]
/// Whether `method path` (path relative to the API root, ids as `{id}`) is a known endpoint.
pub(crate) fn has_endpoint(method: &str, path: &str) -> bool {
    let wanted = format!("{method} {path}");
    schema().endpoints.contains(&wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_schema_parses() {
        let parsed: Result<Schema, _> = serde_json::from_str(SCHEMA_JSON);
        let parsed = parsed.expect("schema parses");
        assert!(parsed.services.len() > 50);
        assert!(parsed.devices.contains_key("TRV_GEN2"));
        assert!(!schema().services.is_empty());
    }

    #[test]
    fn enum_values_come_from_the_schema() {
        assert_eq!(enum_values("ShutterContact", "value"), ["CLOSED", "OPEN"]);
        assert!(enum_values("ShutterContact", "missing").is_empty());
        assert!(enum_values("NoSuchService", "value").is_empty());
    }

    #[test]
    fn writable_needs_writable_service_and_non_read_only_field() {
        assert!(is_writable("RoomClimateControl", "setpointTemperature"));
        // access unknown (null) on a writable service
        assert!(is_writable("Thermostat", "childLock"));
        // explicitly read-only field
        assert!(!is_writable("ValveTappet", "position"));
        // read-only service
        assert!(!is_writable("TemperatureLevel", "temperature"));
        // writable service without state @type
        assert!(!is_writable("ImpulseSwitch", "impulseState"));
        assert!(!is_writable("RoomClimateControl", "noSuchField"));
        assert!(!is_writable("NoSuchService", "value"));
        // known schema gap
        assert!(is_writable("PresenceSimulationConfiguration", "enabled"));
        assert!(!is_writable(
            "PresenceSimulationConfiguration",
            "runningStartTime"
        ));
    }

    #[test]
    fn writable_exceptions_are_still_needed() {
        for (service_id, field_name) in WRITABLE_DESPITE_SCHEMA {
            let service = service(service_id).expect("service exists");
            let field = service.fields.get(*field_name).expect("field exists");
            assert!(
                !service.writable || field.access.as_deref() == Some("r"),
                "{service_id}.{field_name} is writable per schema now: drop the exception"
            );
        }
    }

    #[test]
    fn state_types_operations_and_endpoints() {
        assert_eq!(state_type("PowerSwitch"), Some("powerSwitchState"));
        assert_eq!(state_type("NoSuchService"), None);
        assert!(has_operation("PowerSwitchProgram", "turnOnTemporarily"));
        assert!(!has_operation("PowerSwitchProgram", "explode"));
        assert!(has_endpoint("POST", "/intrusion/actions/arm"));
        assert!(!has_endpoint("POST", "/intrusion/actions/explode"));
        assert!(is_integer("DisplayConfiguration", "displayBrightness"));
        assert!(!is_integer("TemperatureOffset", "offset"));
    }

    #[test]
    fn type_fields() {
        assert_eq!(
            type_enum_values("waterAlarmSystemState", "state"),
            ["ALARM_MUTED", "ALARM_OFF", "WATER_ALARM"]
        );
        assert!(type_enum_values("waterAlarmSystemState", "missing").is_empty());
        assert!(is_type_field_writable("automationRule", "enabled"));
        // explicitly read-only
        assert!(!is_type_field_writable("waterAlarmSystemState", "state"));
        assert!(!is_type_field_writable("automationRule", "noSuchField"));
        assert!(!is_type_field_writable("noSuchType", "enabled"));
    }
}
