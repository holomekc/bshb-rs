//! `/doors-windows/openwindows` → open door/window/other counts and an "any open" sensor.

use serde_json::{Map, Value, json};

use super::{OPEN_WINDOWS, SystemStates, describe as system_entity, text};
use crate::model::{EntityDescription, HaValue, Platform, StateClass};
use crate::states::ServiceStates;

pub(crate) const FEATURE: &str = "doors_windows";
const ANY_OPEN: &str = "any_open";

/// `(role suffix, list suffix, item type, icon)` per category.
const CATEGORIES: &[(&str, &str, &str, &str)] = &[
    ("doors", "Doors", "door", "mdi:door-open"),
    ("windows", "Windows", "window", "mdi:window-open-variant"),
    ("others", "Others", "other", "mdi:lock-open-variant-outline"),
];

pub(crate) fn describe(controller_id: &str, system: &SystemStates) -> Vec<EntityDescription> {
    let Some(doc) = system.get(OPEN_WINDOWS) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (category, list, _, icon) in CATEGORIES {
        if list_of(doc, "all", list).is_empty() {
            continue;
        }
        let role = format!("open_{category}");
        let mut e = system_entity(
            controller_id,
            FEATURE,
            None,
            &role,
            Platform::Sensor,
            &[OPEN_WINDOWS],
        );
        e.translation_key = Some(role.clone());
        e.state_class = Some(StateClass::Measurement);
        e.suggested_display_precision = Some(0);
        e.icon = Some((*icon).to_owned());
        e.has_attributes = true;
        out.push(e);
    }
    if !out.is_empty() {
        let mut e = system_entity(
            controller_id,
            FEATURE,
            None,
            ANY_OPEN,
            Platform::BinarySensor,
            &[OPEN_WINDOWS],
        );
        e.translation_key = Some(ANY_OPEN.to_owned());
        e.device_class = Some("opening".to_owned());
        e.has_attributes = true;
        out.push(e);
    }
    out
}

fn list_of<'a>(doc: &'a Value, prefix: &str, category: &str) -> &'a [Value] {
    doc.get(format!("{prefix}{category}"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn category(
    role: &str,
) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    let name = role.strip_prefix("open_")?;
    CATEGORIES.iter().find(|(c, ..)| *c == name)
}

pub(crate) fn value(role: &str, states: &ServiceStates) -> Option<HaValue> {
    let doc = states.get(OPEN_WINDOWS)?;
    if role == ANY_OPEN {
        let lists: Vec<&Value> = CATEGORIES
            .iter()
            .filter_map(|(_, list, ..)| doc.get(format!("open{list}")))
            .filter(|l| l.is_array())
            .collect();
        if lists.is_empty() {
            return None;
        }
        return Some(HaValue::Bool(
            lists
                .iter()
                .any(|l| l.as_array().is_some_and(|a| !a.is_empty())),
        ));
    }
    let (_, list, ..) = category(role)?;
    let open = doc.get(format!("open{list}"))?.as_array()?;
    #[expect(clippy::cast_precision_loss, reason = "small counts")]
    Some(HaValue::Number(open.len() as f64))
}

/// `{"name", "room", "device_id"}` of a list entry.
fn item(entry: &Value, kind: Option<&str>) -> Value {
    let mut out = json!({
        "name": text(entry, "name"),
        "room": text(entry, "roomName"),
        "device_id": text(entry, "identifier"),
    });
    if let (Some(kind), Some(map)) = (kind, out.as_object_mut()) {
        map.insert("type".to_owned(), json!(kind));
    }
    out
}

pub(crate) fn attributes(role: &str, states: &ServiceStates) -> Option<Map<String, Value>> {
    let doc = states.get(OPEN_WINDOWS)?;
    let mut out = Map::new();
    if role == ANY_OPEN {
        let open: Vec<Value> = CATEGORIES
            .iter()
            .flat_map(|(_, list, kind, _)| {
                list_of(doc, "open", list)
                    .iter()
                    .map(|e| item(e, Some(kind)))
            })
            .collect();
        out.insert("open".to_owned(), Value::Array(open));
        return Some(out);
    }
    let (_, list, ..) = category(role)?;
    for (key, prefix) in [
        ("open", "open"),
        ("bypassed", "bypassed"),
        ("unknown", "unknown"),
    ] {
        let entries = list_of(doc, prefix, list)
            .iter()
            .map(|e| item(e, None))
            .collect();
        out.insert(key.to_owned(), Value::Array(entries));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Value {
        json!({
            "allDoors": [{"identifier": "d1", "name": "Front door", "roomName": "Hall"}],
            "openDoors": [],
            "allWindows": [
                {"identifier": "w1", "name": "Window left", "roomName": "Living room"},
                {"identifier": "w2", "name": "Window right", "roomName": "Living room"}
            ],
            "openWindows": [{"identifier": "w2", "name": "Window right", "roomName": "Living room"}],
            "bypassedWindows": [{"identifier": "w1", "name": "Window left", "roomName": "Living room"}],
            "allOthers": [],
            "openOthers": []
        })
    }

    fn system() -> SystemStates {
        let mut s = SystemStates::new();
        s.insert_source(OPEN_WINDOWS, 200, doc());
        s
    }

    #[test]
    fn entities_per_used_category() {
        let roles: Vec<String> = describe("c", &system())
            .into_iter()
            .map(|e| e.role)
            .collect();
        assert_eq!(roles, ["open_doors", "open_windows", "any_open"]);
        assert!(describe("c", &SystemStates::new()).is_empty());
    }

    #[test]
    fn counts_and_any_open() {
        let s = system();
        let states = s.service_states();
        assert_eq!(value("open_windows", &states), Some(HaValue::Number(1.0)));
        assert_eq!(value("open_doors", &states), Some(HaValue::Number(0.0)));
        assert_eq!(value("any_open", &states), Some(HaValue::Bool(true)));
        assert_eq!(value("open_unknown", &states), None);
        let mut closed = SystemStates::new();
        closed.insert_source(
            OPEN_WINDOWS,
            200,
            json!({"openDoors": [], "openWindows": []}),
        );
        assert_eq!(
            value("any_open", &closed.service_states()),
            Some(HaValue::Bool(false))
        );
        closed.insert_source(OPEN_WINDOWS, 200, json!({}));
        assert_eq!(value("any_open", &closed.service_states()), None);
    }

    #[test]
    fn lists_as_attributes() {
        let s = system();
        let states = s.service_states();
        let windows = attributes("open_windows", &states).unwrap_or_default();
        assert_eq!(
            windows["open"],
            json!([{"name": "Window right", "room": "Living room", "device_id": "w2"}])
        );
        assert_eq!(windows["bypassed"][0]["name"], "Window left");
        assert_eq!(windows["unknown"], json!([]));
        let any = attributes("any_open", &states).unwrap_or_default();
        assert_eq!(any["open"][0]["type"], "window");
    }
}
