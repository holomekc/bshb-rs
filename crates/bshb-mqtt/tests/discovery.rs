//! Discovery payloads of a complete installation: snapshot and consistency checks.
//!
//! Run with `UPDATE_SNAPSHOTS=1` to rewrite `tests/snapshots/discovery.json` after an
//! intended change, then review the diff.

mod support;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use support::{Harness, installation};

const SNAPSHOT: &str = "tests/snapshots/discovery.json";

async fn retained() -> BTreeMap<String, String> {
    let mut h = Harness::new(installation());
    h.start().await;
    h.publisher.retained()
}

#[expect(clippy::unwrap_used, reason = "test helper")]
fn configs(retained: &BTreeMap<String, String>) -> BTreeMap<String, Value> {
    retained
        .iter()
        .filter(|(t, _)| t.starts_with("homeassistant/"))
        .map(|(t, p)| (t.clone(), serde_json::from_str(p).unwrap()))
        .collect()
}

#[tokio::test]
async fn discovery_snapshot() {
    let configs = configs(&retained().await);
    let actual = serde_json::to_string_pretty(&configs).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(SNAPSHOT);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        expected == actual,
        "discovery payloads differ from {SNAPSHOT}; rerun with UPDATE_SNAPSHOTS=1 and review"
    );
}

fn str_list(v: &Value) -> Vec<&str> {
    v.as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

#[tokio::test]
async fn every_config_is_complete_and_consistent() {
    let retained = retained().await;
    let configs = configs(&retained);
    assert!(
        configs
            .values()
            .any(|c| c.get("json_attributes_topic").is_some()),
        "no entity with attributes"
    );
    let mut unique_ids = BTreeSet::new();
    let mut platforms = BTreeSet::new();
    for (topic, c) in &configs {
        let levels: Vec<&str> = topic.split('/').collect();
        assert_eq!(levels.len(), 5, "{topic}");
        let platform = levels[1];
        platforms.insert(platform);
        assert!(!str_list(&c["device"]["identifiers"]).is_empty(), "{topic}");
        if platform == "device_automation" {
            // device triggers listen to the state topic of their event entity
            assert_eq!(c["automation_type"], "trigger");
            assert!(c["type"].as_str().is_some_and(|t| !t.is_empty()));
            assert!(c["subtype"].as_str().is_some_and(|t| !t.is_empty()));
            assert!(c["payload"].as_str().is_some_and(|t| !t.is_empty()));
            let event = c["topic"].as_str().unwrap();
            let listened = configs
                .values()
                .find(|other| other["state_topic"] == event)
                .unwrap_or_else(|| panic!("{topic}: no entity publishes {event}"));
            assert!(
                str_list(&listened["event_types"]).contains(&c["payload"].as_str().unwrap()),
                "{topic}"
            );
            continue;
        }
        let unique_id = c["unique_id"].as_str().unwrap();
        assert!(unique_ids.insert(unique_id), "duplicate {unique_id}");
        assert!(unique_id.starts_with("bshb_"), "{topic}");
        assert_eq!(
            levels[3],
            bshb_mqtt::topics::sanitize(unique_id.trim_start_matches("bshb_")),
            "{topic}"
        );
        assert!(
            c["device"]["name"].as_str().is_some_and(|n| !n.is_empty()),
            "{topic}"
        );
        assert_eq!(c["origin"]["name"], "bshb-mqtt");
        match c.get("name") {
            None | Some(Value::Null) => {}
            Some(Value::String(n)) => assert!(!n.is_empty(), "{topic}"),
            Some(other) => panic!("{topic}: name {other}"),
        }
        if !topic.ends_with("_bridge/config") {
            let entity_id = c["default_entity_id"].as_str().unwrap_or_default();
            let object_id = entity_id
                .strip_prefix(&format!("{platform}."))
                .unwrap_or_else(|| panic!("{topic}: default_entity_id {entity_id}"));
            assert!(
                !object_id.is_empty()
                    && object_id
                        .chars()
                        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_'),
                "{topic}: {entity_id}"
            );
            let availability = c["availability"].as_array().unwrap();
            assert_eq!(availability[0]["topic"], "bshb/bridge/state");
            assert_eq!(c["availability_mode"], "all");
        }
        let topic_of = |key: &str| {
            c[key]
                .as_str()
                .unwrap_or_else(|| panic!("{topic}: {key} missing"))
                .to_owned()
        };
        let state = |key: &str| retained.get(&topic_of(key)).cloned();
        if c.get("json_attributes_topic").is_some() {
            let attributes: Value =
                serde_json::from_str(&state("json_attributes_topic").unwrap()).unwrap();
            assert!(attributes.is_object(), "{topic}");
        }
        let command = |key: &str| {
            let t = topic_of(key);
            assert!(
                t.starts_with("bshb/") && t.ends_with("/set"),
                "{topic}: {t}"
            );
        };
        match platform {
            "sensor" => {
                let value = state("state_topic").unwrap_or_default();
                let options = str_list(&c["options"]);
                if options.is_empty() {
                    assert_ne!(c["device_class"], "enum", "{topic}");
                } else {
                    assert_eq!(c["device_class"], "enum", "{topic}");
                    assert!(c.get("unit_of_measurement").is_none(), "{topic}");
                    assert!(c.get("state_class").is_none(), "{topic}");
                    assert!(
                        value == "None" || options.contains(&value.as_str()),
                        "{topic}: {value} not in {options:?}"
                    );
                }
            }
            "binary_sensor" => {
                if !topic.ends_with("_bridge/config") {
                    let value = state("state_topic").unwrap_or_default();
                    assert!(
                        ["ON", "OFF", "None"].contains(&value.as_str()),
                        "{topic}: {value}"
                    );
                }
            }
            "switch" => {
                command("command_topic");
                let value = state("state_topic").unwrap_or_default();
                assert!(
                    ["ON", "OFF", "None"].contains(&value.as_str()),
                    "{topic}: {value}"
                );
            }
            "number" => {
                command("command_topic");
                let (min, max, step) = (
                    c["min"].as_f64().unwrap(),
                    c["max"].as_f64().unwrap(),
                    c["step"].as_f64().unwrap(),
                );
                assert!(min < max && step > 0.0, "{topic}");
                let value = state("state_topic").unwrap_or_default();
                assert!(
                    value == "None" || value.parse::<f64>().is_ok(),
                    "{topic}: {value}"
                );
            }
            "select" => {
                command("command_topic");
                let options = str_list(&c["options"]);
                assert!(!options.is_empty(), "{topic}");
                let value = state("state_topic").unwrap_or_default();
                assert!(
                    value == "None" || options.contains(&value.as_str()),
                    "{topic}: {value} not in {options:?}"
                );
            }
            "button" => command("command_topic"),
            "update" => {
                command("command_topic");
                assert_eq!(c["payload_install"], "INSTALL");
                let value: Value = serde_json::from_str(&state("state_topic").unwrap()).unwrap();
                assert!(value["installed_version"].is_string(), "{topic}");
            }
            "event" => {
                assert!(!str_list(&c["event_types"]).is_empty(), "{topic}");
                assert!(
                    state("state_topic").is_none(),
                    "{topic}: events are not retained"
                );
            }
            "climate" => {
                command("temperature_command_topic");
                command("mode_command_topic");
                let modes = str_list(&c["modes"]);
                assert!(!modes.is_empty(), "{topic}");
                assert!(c["min_temp"].as_f64() < c["max_temp"].as_f64());
                let value: Value =
                    serde_json::from_str(&state("mode_state_topic").unwrap()).unwrap();
                assert!(
                    value["hvac_mode"].is_null()
                        || modes.contains(&value["hvac_mode"].as_str().unwrap())
                );
                if let Some(presets) = c.get("preset_modes") {
                    assert!(!str_list(presets).contains(&"none"), "{topic}");
                    command("preset_mode_command_topic");
                }
            }
            "alarm_control_panel" => {
                command("command_topic");
                assert!(!str_list(&c["supported_features"]).is_empty());
                assert!(state("state_topic").is_some());
            }
            "cover" => {
                command("command_topic");
                command("set_position_topic");
                assert!(state("state_topic").is_some());
            }
            "light" => {
                command("command_topic");
                assert_eq!(c["schema"], "json");
                let modes = str_list(&c["supported_color_modes"]);
                assert!(!modes.is_empty());
                assert!(!modes.contains(&"onoff") || modes.len() == 1);
                let value: Value = serde_json::from_str(&state("state_topic").unwrap()).unwrap();
                if let Some(mode) = value["color_mode"].as_str() {
                    assert!(modes.contains(&mode), "{topic}: {mode}");
                }
            }
            other => panic!("unexpected platform {other}"),
        }
    }
    for platform in [
        "alarm_control_panel",
        "binary_sensor",
        "button",
        "climate",
        "cover",
        "device_automation",
        "event",
        "light",
        "number",
        "select",
        "sensor",
        "switch",
        "update",
    ] {
        assert!(
            platforms.contains(platform),
            "no {platform} in the installation"
        );
    }
}

#[tokio::test]
async fn german_names() {
    let mut h = Harness::with_settings(installation(), |s| s.language = bshb_ha::Language::De);
    h.start().await;
    let configs = configs(&h.publisher.retained());
    let names: BTreeSet<&str> = configs
        .values()
        .filter_map(|c| c["name"].as_str())
        .collect();
    assert!(names.contains("Bridge-Verbindung"));
    assert!(names.contains("Temperatur-Offset"), "{names:?}");
    // entity ids stay English
    let entity_ids: BTreeSet<&str> = configs
        .values()
        .filter_map(|c| c["default_entity_id"].as_str())
        .collect();
    assert!(
        entity_ids.contains("switch.radiator_thermostat_1_child_lock"),
        "{entity_ids:?}"
    );
}
