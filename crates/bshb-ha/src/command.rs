//! Translation of Home Assistant commands into SHC requests.

use serde_json::{Map, Value, json};

use crate::entities::option_key;
use crate::model::{Command, CommandError, EntityDescription, HaCommand, Method};
use crate::spec::{self, Kind};
use crate::{alarm, climate, controller, cover, light, schema, system};

/// SHC requests that execute `cmd` on `entity`, in order. Only fields that are writable per
/// schema are written.
pub fn command(entity: &EntityDescription, cmd: &HaCommand) -> Result<Vec<Command>, CommandError> {
    if let Some(spec) = spec::find(&entity.service_id, &entity.role) {
        return simple(spec.service, spec.kind, entity, cmd).map(|c| vec![c]);
    }
    match (entity.service_id.as_str(), entity.role.as_str()) {
        (climate::SERVICE, climate::ROLE) => match cmd {
            HaCommand::SetTemporaryTemperature { .. } => system::temporary(entity, cmd),
            _ => climate::command(entity, cmd),
        }
        .map(|c| vec![c]),
        (alarm::SERVICE, alarm::ROLE) => alarm::command(entity, cmd).map(|c| vec![c]),
        (cover::SERVICE, cover::ROLE) => cover::command(entity, cmd).map(|c| vec![c]),
        (_, light::ROLE) => light::command(entity, cmd),
        (_, controller::SCENARIO_ROLE | controller::USER_DEFINED_STATE_ROLE) => {
            controller::command(entity, cmd).map(|c| vec![c])
        }
        _ if system::handles(entity) => system::command(entity, cmd, None),
        _ => Err(unsupported(entity, cmd)),
    }
}

fn simple(
    service: &str,
    kind: Kind,
    entity: &EntityDescription,
    cmd: &HaCommand,
) -> Result<Command, CommandError> {
    let device = entity.device_id.as_str();
    match (kind, cmd) {
        (Kind::SwitchEnum { field, on, .. }, HaCommand::TurnOn) => {
            put(device, service, &[(field, json!(on))])
        }
        (Kind::SwitchEnum { field, off, .. }, HaCommand::TurnOff) => {
            put(device, service, &[(field, json!(off))])
        }
        (Kind::SwitchFlag(field), HaCommand::TurnOn) => {
            put(device, service, &[(field, json!(true))])
        }
        (Kind::SwitchFlag(field), HaCommand::TurnOff) => {
            put(device, service, &[(field, json!(false))])
        }
        (Kind::Number { field, .. }, HaCommand::SetValue(v)) => {
            check_range(*v, entity.min, entity.max)?;
            put(device, service, &[(field, number(service, field, *v))])
        }
        (Kind::Select { field, .. }, HaCommand::SelectOption(option)) => {
            let raw = raw_option(service, field, option, &entity.options)?;
            put(device, service, &[(field, json!(raw))])
        }
        (Kind::PutButton { field, value }, HaCommand::Press) => {
            put(device, service, &[(field, json!(value))])
        }
        (Kind::OperationButton(operation), HaCommand::Press) => Ok(Command::Operation {
            device_id: device.to_owned(),
            service_id: service.to_owned(),
            operation: operation.to_owned(),
            body: Some(json!([])),
        }),
        (Kind::RestButton(path), HaCommand::Press) => Ok(Command::Rest {
            method: Method::Post,
            path: path.to_owned(),
            body: None,
        }),
        _ => Err(unsupported(entity, cmd)),
    }
}

/// `PUT …/state` with the schema `@type` of `service` and `fields`, all of which must be
/// writable.
pub(crate) fn put(
    device_id: &str,
    service: &str,
    fields: &[(&str, Value)],
) -> Result<Command, CommandError> {
    let mut patch = Map::new();
    for (field, value) in fields {
        if !schema::is_writable(service, field) {
            return Err(CommandError::NotWritable {
                service: service.to_owned(),
                field: (*field).to_owned(),
            });
        }
        patch.insert((*field).to_owned(), value.clone());
    }
    // `is_writable` guarantees a state type for every written field.
    let state_type = schema::state_type(service).unwrap_or_default();
    patch.insert("@type".to_owned(), json!(state_type));
    Ok(Command::PutState {
        device_id: device_id.to_owned(),
        service_id: service.to_owned(),
        patch: Value::Object(patch),
    })
}

pub(crate) fn unsupported(entity: &EntityDescription, cmd: &HaCommand) -> CommandError {
    let command = serde_json::to_value(cmd)
        .ok()
        .and_then(|v| v.get("command").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_default();
    CommandError::Unsupported {
        unique_id: entity.unique_id.clone(),
        platform: entity.platform,
        command,
    }
}

pub(crate) fn check_range(
    value: f64,
    min: Option<f64>,
    max: Option<f64>,
) -> Result<(), CommandError> {
    let (min, max) = (min.unwrap_or(f64::MIN), max.unwrap_or(f64::MAX));
    if value.is_finite() && value >= min && value <= max {
        Ok(())
    } else {
        Err(CommandError::OutOfRange { value, min, max })
    }
}

/// Integer schema fields get an integer JSON number.
pub(crate) fn number(service: &str, field: &str, value: f64) -> Value {
    if schema::is_integer(service, field) {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "range checked by the caller, rounded"
        )]
        let int = value.round() as i64;
        json!(int)
    } else {
        json!(value)
    }
}

/// The raw schema value of an option key the entity offers.
fn raw_option(
    service: &str,
    field: &str,
    option: &str,
    offered: &[String],
) -> Result<&'static str, CommandError> {
    if !offered.iter().any(|o| o == option) {
        return Err(CommandError::InvalidOption(option.to_owned()));
    }
    schema::enum_values(service, field)
        .iter()
        .find(|raw| option_key(raw) == option)
        .map(String::as_str)
        .ok_or_else(|| CommandError::InvalidOption(option.to_owned()))
}
