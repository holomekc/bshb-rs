//! `/messages` → message count, latest-message event and Home Assistant repair issues.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::time::rfc3339;
use super::{MESSAGES, SystemStates, describe as system_entity, device_name, items, text};
use crate::entities::option_key;
use crate::model::{
    Command, EntityDescription, EventValue, Features, HaValue, Method, Platform, StateClass,
    encode_segment,
};
use crate::states::{ServiceStates, as_number};

pub(crate) const FEATURE: &str = "messages";
const COUNT: &str = "messages";
const EVENT: &str = "message";
/// Message categories; the event type of a message is its category.
const CATEGORIES: &[&str] = &["info", "sw_update", "warning", "error", "alarm"];
const FALLBACK_CATEGORY: &str = "info";
/// Message codes with their own issue texts; others use [`GENERIC_ISSUE`].
const KNOWN_CODES: &[&str] = &["device_unavailable", "intrusion_alarm"];
const GENERIC_ISSUE: &str = "controller_message";

/// Translation keys under `issues.` in the translation files.
#[cfg(test)]
pub(crate) fn issue_keys() -> Vec<&'static str> {
    let mut keys = KNOWN_CODES.to_vec();
    keys.push(GENERIC_ISSUE);
    keys
}

pub(crate) fn describe(controller_id: &str, system: &SystemStates) -> Vec<EntityDescription> {
    if system.get(MESSAGES).is_none() {
        return Vec::new();
    }
    let mut count = system_entity(
        controller_id,
        FEATURE,
        None,
        COUNT,
        Platform::Sensor,
        &[MESSAGES],
    );
    count.translation_key = Some(COUNT.to_owned());
    count.state_class = Some(StateClass::Measurement);
    count.suggested_display_precision = Some(0);
    count.icon = Some("mdi:message-alert-outline".to_owned());
    count.has_attributes = true;
    let mut event = system_entity(
        controller_id,
        FEATURE,
        None,
        EVENT,
        Platform::Event,
        &[MESSAGES],
    );
    event.translation_key = Some(EVENT.to_owned());
    event.icon = Some("mdi:message-badge-outline".to_owned());
    event.has_attributes = true;
    event.features = Features::Event {
        event_types: CATEGORIES.iter().map(|c| (*c).to_owned()).collect(),
    };
    vec![count, event]
}

fn messages<'a>(states: &ServiceStates<'a>) -> Option<Vec<&'a Value>> {
    let list = states.get(MESSAGES)?;
    list.is_array().then(|| items(Some(list)).collect())
}

fn code(message: &Value) -> Option<&str> {
    message.get("messageCode").and_then(|c| text(c, "name"))
}

fn category(message: &Value) -> Option<&str> {
    message.get("messageCode").and_then(|c| text(c, "category"))
}

fn event_type(message: &Value) -> String {
    category(message)
        .map(option_key)
        .filter(|c| CATEGORIES.contains(&c.as_str()))
        .unwrap_or_else(|| FALLBACK_CATEGORY.to_owned())
}

fn timestamp(message: &Value) -> f64 {
    message
        .get("timestamp")
        .and_then(as_number)
        .unwrap_or_default()
}

fn latest<'a>(states: &ServiceStates<'a>) -> Option<&'a Value> {
    messages(states)?
        .into_iter()
        .filter(|m| text(m, "id").is_some())
        .max_by(|a, b| timestamp(a).total_cmp(&timestamp(b)))
}

pub(crate) fn value(entity: &EntityDescription, states: &ServiceStates) -> Option<HaValue> {
    match entity.role.as_str() {
        COUNT => {
            #[expect(clippy::cast_precision_loss, reason = "small counts")]
            let count = messages(states)?.len() as f64;
            Some(HaValue::Number(count))
        }
        EVENT => {
            let message = latest(states)?;
            Some(HaValue::Event(EventValue {
                event_type: event_type(message),
                id: text(message, "id")?.to_owned(),
            }))
        }
        _ => None,
    }
}

fn summary(message: &Value) -> Value {
    json!({
        "id": text(message, "id"),
        "code": code(message).map(option_key),
        "category": category(message).map(option_key),
        "source_type": text(message, "sourceType").map(option_key),
        "source_id": text(message, "sourceId"),
        "timestamp": rfc3339(message.get("timestamp")),
    })
}

pub(crate) fn attributes(role: &str, states: &ServiceStates) -> Option<Map<String, Value>> {
    let mut out = Map::new();
    match role {
        COUNT => {
            let list = messages(states)?.into_iter().map(summary).collect();
            out.insert("messages".to_owned(), Value::Array(list));
        }
        EVENT => {
            let message = latest(states)?;
            if let Value::Object(map) = summary(message) {
                out.extend(map);
            }
            out.insert(
                "arguments".to_owned(),
                message.get("arguments").cloned().unwrap_or(Value::Null),
            );
        }
        _ => return None,
    }
    Some(out)
}

/// Severity of a [`RepairIssue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueSeverity {
    Critical,
    Error,
    Warning,
}

/// A controller message as Home Assistant repair issue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepairIssue {
    /// Stable issue id: the message id.
    pub id: String,
    /// Key under `issues.` in the translations: the lowercase message code where texts exist,
    /// else `controller_message`.
    pub translation_key: String,
    /// The message arguments plus `code`, `category`, `source_type`, `source_id` and `device`
    /// (device name or source id), all as text.
    pub translation_placeholders: BTreeMap<String, String>,
    pub severity: IssueSeverity,
    /// Fixing (dismissing) the issue deletes the message on the controller.
    pub fix: Command,
}

/// Repair issues for the current messages: `ALARM` → critical, `ERROR` → error, `WARNING` and
/// unknown categories → warning. `INFO` and `SW_UPDATE` messages are notes, not problems, and
/// yield no issue.
pub fn repair_issues(system: &SystemStates) -> Vec<RepairIssue> {
    let states = system.service_states();
    let Some(list) = messages(&states) else {
        return Vec::new();
    };
    list.into_iter()
        .filter_map(|message| issue(message, &states))
        .collect()
}

fn issue(message: &Value, states: &ServiceStates) -> Option<RepairIssue> {
    let id = text(message, "id")?;
    let severity = match category(message).map(str::to_ascii_uppercase).as_deref() {
        Some("INFO" | "SW_UPDATE") => return None,
        Some("ALARM") => IssueSeverity::Critical,
        Some("ERROR") => IssueSeverity::Error,
        _ => IssueSeverity::Warning,
    };
    let code = code(message).map(option_key).unwrap_or_default();
    let translation_key = if KNOWN_CODES.contains(&code.as_str()) {
        code.clone()
    } else {
        GENERIC_ISSUE.to_owned()
    };
    let mut placeholders = BTreeMap::new();
    if let Some(Value::Object(arguments)) = message.get("arguments") {
        for (key, value) in arguments {
            let value = match value {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            placeholders.insert(key.clone(), value);
        }
    }
    let source_id = text(message, "sourceId").unwrap_or_default();
    let device = device_name(states, source_id).unwrap_or(source_id);
    for (key, value) in [
        ("code", code.as_str()),
        (
            "category",
            &category(message).map(option_key).unwrap_or_default(),
        ),
        (
            "source_type",
            &text(message, "sourceType")
                .map(option_key)
                .unwrap_or_default(),
        ),
        ("source_id", source_id),
        ("device", device),
    ] {
        placeholders.insert(key.to_owned(), value.to_owned());
    }
    Some(RepairIssue {
        id: id.to_owned(),
        translation_key,
        translation_placeholders: placeholders,
        severity,
        fix: Command::Rest {
            method: Method::Delete,
            path: format!("/messages/{}", encode_segment(id)),
            body: None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema;

    fn system() -> SystemStates {
        let mut s = SystemStates::new();
        s.insert_source(
            MESSAGES,
            200,
            json!([
                {"@type": "message", "id": "m-1", "messageCode": {"name": "UPDATE_SUCCESS", "category": "SW_UPDATE"},
                 "sourceType": "CONTROLLER", "timestamp": 1_797_823_800_000_u64, "arguments": {"version": "1.1"}},
                {"@type": "message", "id": "m-2", "messageCode": {"name": "DEVICE_UNAVAILABLE", "category": "WARNING"},
                 "sourceType": "DEVICE", "sourceId": "dev:1", "timestamp": 200, "arguments": {"deviceModel": "PLUG_COMPACT"}},
                {"@type": "message", "id": "m 3", "messageCode": {"name": "INTRUSION_ALARM", "category": "ALARM"},
                 "sourceType": "SERVICE", "timestamp": 100},
                {"@type": "message", "id": "m-4", "messageCode": {"name": "SOMETHING_NEW", "category": "NEW_CATEGORY"},
                 "timestamp": 50, "arguments": {"count": 2}}
            ]),
        );
        s.insert_source("/devices", 200, json!([{"id": "dev:1", "name": "Plug"}]));
        s
    }

    #[test]
    fn count_and_latest_event() {
        let s = system();
        let entities = describe("c", &s);
        let states = s.service_states();
        assert_eq!(value(&entities[0], &states), Some(HaValue::Number(4.0)));
        assert_eq!(
            value(&entities[1], &states),
            Some(HaValue::Event(EventValue {
                event_type: "sw_update".into(),
                id: "m-1".into()
            }))
        );
        let attrs = attributes(EVENT, &states).unwrap_or_default();
        assert_eq!(attrs["code"], "update_success");
        assert_eq!(attrs["timestamp"], "2026-12-21T03:30:00Z");
        assert_eq!(attrs["arguments"], json!({"version": "1.1"}));
        let list = attributes(COUNT, &states).unwrap_or_default();
        assert_eq!(list["messages"][1]["source_id"], "dev:1");
        assert_eq!(list["messages"][1]["timestamp"], "1970-01-01T00:00:00.200Z");
        assert!(describe("c", &SystemStates::new()).is_empty());
    }

    #[test]
    fn unknown_categories_fall_back() {
        assert_eq!(
            event_type(&json!({"messageCode": {"category": "NEW"}})),
            "info"
        );
        assert_eq!(event_type(&json!({})), "info");
        assert_eq!(
            event_type(&json!({"messageCode": {"category": "ALARM"}})),
            "alarm"
        );
    }

    #[test]
    fn issues_from_problem_messages() {
        let issues = repair_issues(&system());
        let ids: Vec<&str> = issues.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["m-2", "m 3", "m-4"]);
        let unavailable = &issues[0];
        assert_eq!(unavailable.translation_key, "device_unavailable");
        assert_eq!(unavailable.severity, IssueSeverity::Warning);
        assert_eq!(unavailable.translation_placeholders["device"], "Plug");
        assert_eq!(
            unavailable.translation_placeholders["deviceModel"],
            "PLUG_COMPACT"
        );
        assert_eq!(issues[1].severity, IssueSeverity::Critical);
        assert_eq!(issues[1].fix.path(), "/messages/m%203");
        assert_eq!(issues[1].fix.method(), Method::Delete);
        assert!(schema::has_endpoint("DELETE", "/messages/{id}"));
        let generic = &issues[2];
        assert_eq!(generic.translation_key, "controller_message");
        assert_eq!(generic.translation_placeholders["code"], "something_new");
        assert_eq!(generic.translation_placeholders["count"], "2");
        assert_eq!(generic.translation_placeholders["device"], "");
        assert!(repair_issues(&SystemStates::new()).is_empty());
    }
}
