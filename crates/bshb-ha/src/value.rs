//! Current values of entities.

use serde_json::Value;

use crate::entities::option_key;
use crate::model::{EntityDescription, HaValue};
use crate::spec::{self, Kind};
use crate::states::ServiceStates;
use crate::system::time;
use crate::{alarm, climate, controller, cover, event, light, system};

/// Current Home Assistant value of `entity`, computed from the states of its device (see
/// [`EntityDescription::sources`]). Missing or unexpected data yields [`HaValue::Unknown`].
pub fn value(entity: &EntityDescription, states: &ServiceStates) -> HaValue {
    if let Some(spec) = spec::find(&entity.service_id, &entity.role) {
        return simple(spec.service, spec.kind, entity, states);
    }
    match (entity.service_id.as_str(), entity.role.as_str()) {
        (climate::SERVICE, climate::ROLE) => climate::value(entity, states),
        (alarm::SERVICE, alarm::ROLE) => alarm::value(states),
        (cover::SERVICE, cover::ROLE) => cover::value(states),
        (event::KEYPAD, event::KEYPAD_ROLE) => event::keypad_value(entity, states),
        (event::MOTION, event::MOTION_ROLE) => event::motion_value(states),
        (_, light::ROLE) => light::value(entity, states),
        (_, controller::USER_DEFINED_STATE_ROLE) => {
            controller::user_defined_state_value(entity, states)
        }
        _ => system::value(entity, states),
    }
}

/// When (milliseconds since the epoch) `value` of `entity` changes without new controller data,
/// e.g. motion turning off after its hold time; `None` if it does not. Consumers re-evaluate the
/// entity then. Needs [`ServiceStates::set_now`].
pub fn expires_at(entity: &EntityDescription, states: &ServiceStates) -> Option<u64> {
    if system::handles(entity) {
        return system::expires_at(entity, states);
    }
    let spec = spec::find(&entity.service_id, &entity.role)?;
    let Kind::Recent { field, hold_ms } = spec.kind else {
        return None;
    };
    let Recent::Until(until) = recent(spec.service, field, hold_ms, states)? else {
        return None;
    };
    (states.now()? < until).then_some(until)
}

/// A timestamp field plus hold time.
enum Recent {
    /// Nothing happened yet.
    Never,
    /// End of the hold time (milliseconds since the epoch).
    Until(u64),
}

/// `None` without state, clock or with an unreadable timestamp.
fn recent(service: &str, field: &str, hold_ms: u64, states: &ServiceStates) -> Option<Recent> {
    states.get(service)?;
    states.now()?;
    match states.field(service, field) {
        None => Some(Recent::Never),
        Some(stamp) => {
            let at = stamp.as_str().and_then(time::parse_millis)?;
            Some(Recent::Until(at.saturating_add(hold_ms)))
        }
    }
}

fn simple(
    service: &str,
    kind: Kind,
    entity: &EntityDescription,
    states: &ServiceStates,
) -> HaValue {
    let value = match kind {
        Kind::Measure(field) | Kind::Number { field, .. } => {
            states.number(service, field).map(HaValue::Number)
        }
        Kind::Enum(field) | Kind::Select { field, .. } => states
            .text(service, field)
            .map(option_key)
            .filter(|key| entity.options.contains(key))
            .map(HaValue::Text),
        Kind::Timestamp(field) => states
            .text(service, field)
            .map(|t| HaValue::Text(t.to_owned())),
        Kind::OneOf(field, on) => states
            .text(service, field)
            .map(|v| HaValue::Bool(on.contains(&v))),
        Kind::Flag(field) | Kind::SwitchFlag(field) => {
            states.flag(service, field).map(HaValue::Bool)
        }
        Kind::Recent { field, hold_ms } => recent(service, field, hold_ms, states).map(|recent| {
            HaValue::Bool(matches!(recent, Recent::Until(until) if states.now() < Some(until)))
        }),
        Kind::Fault(types) => states.get(service).map(|state| {
            HaValue::Bool(has_fault(states.faults(service), types) || has_fault(state, types))
        }),
        Kind::SwitchEnum { field, on, off } => match states.text(service, field) {
            Some(v) if v == on => Some(HaValue::Bool(true)),
            Some(v) if v == off => Some(HaValue::Bool(false)),
            _ => None,
        },
        Kind::PutButton { .. } | Kind::OperationButton(_) | Kind::RestButton(_) => None,
    };
    value.unwrap_or(HaValue::Unknown)
}

/// `faults` is `{"entries": [{"type": …}]}` (or the entry list itself), either at document
/// level or inside the state; missing `faults` means no fault.
fn has_fault(faults: &Value, types: &[&str]) -> bool {
    let faults = faults.get("faults").unwrap_or(faults);
    let entries = faults.get("entries").or(Some(faults));
    entries
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.get("type").and_then(Value::as_str))
        .any(|t| types.is_empty() || types.contains(&t))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn faults() {
        let low = json!({"faults": {"entries": [{"type": "LOW_BATTERY", "category": "WARNING"}]}});
        assert!(has_fault(&low, &["LOW_BATTERY"]));
        assert!(has_fault(&low, &[]));
        assert!(!has_fault(&low, &["CRITICALLY_LOW_BATTERY"]));
        assert!(!has_fault(&Value::Null, &[]));
        assert!(!has_fault(&json!({"faults": {}}), &[]));
        assert!(has_fault(&json!({"faults": [{"type": "X"}]}), &[]));
    }
}
