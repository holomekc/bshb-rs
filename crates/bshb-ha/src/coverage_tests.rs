//! Checks over synthetic devices of every model in the schema.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::model::{EntityDescription, Features, Platform};
use crate::spec::{SPECS, When};
use crate::system::{SystemStates, issue_keys, system_entities};
use crate::{entities, schema};

const EN: &str = include_str!("../translations/en.json");
const DE: &str = include_str!("../translations/de.json");

/// A state with every schema field set to a value of its type.
fn full_state(service_id: &str) -> Value {
    let mut state = Map::new();
    if let Some(service) = schema::service(service_id) {
        for (name, field) in &service.fields {
            let value = match field.kind.as_deref() {
                Some("number" | "integer") => json!(1),
                Some("boolean") => json!(false),
                Some("array") => json!([]),
                Some("object") => json!({}),
                _ => field
                    .values
                    .as_ref()
                    .and_then(|v| v.first())
                    .map_or(json!(""), |v| json!(v)),
            };
            state.insert(name.clone(), value);
        }
    }
    Value::Object(state)
}

fn synthetic(model: &str, services: &[String], profile: &str) -> Vec<EntityDescription> {
    let device_id = format!("device:{model}:{profile}");
    let operations: Vec<&str> = SPECS
        .iter()
        .filter_map(|s| match s.when {
            When::Operation(op) => Some(op),
            _ => None,
        })
        .collect();
    let documents: Vec<Value> = services
        .iter()
        .map(|id| json!({"id": id, "deviceId": device_id, "state": full_state(id), "operations": operations}))
        .collect();
    let device = json!({"id": device_id, "deviceModel": model, "profile": profile, "deviceServiceIds": services});
    entities(&device, &documents)
}

fn all_entities() -> Vec<EntityDescription> {
    let mut out = Vec::new();
    for (model, device) in &schema::schema().devices {
        for profile in ["GENERIC", "ENTRANCE_DOOR"] {
            out.extend(synthetic(model, &device.services, profile));
        }
    }
    // virtual devices whose services the schema does not list, and every mapped service
    let every: BTreeSet<String> = SPECS.iter().map(|s| s.service.to_owned()).collect();
    let extra = [
        (
            "INTRUSION_DETECTION_SYSTEM",
            vec!["SurveillanceAlarm", "IntrusionDetectionControl"],
        ),
        (
            "SMOKE_DETECTION_SYSTEM",
            vec!["SurveillanceAlarm", "SmokeDetectionControl"],
        ),
        ("VENTILATION_SERVICE", vec!["VentilationDelay"]),
    ];
    for (model, services) in extra {
        let services: Vec<String> = services.into_iter().map(str::to_owned).collect();
        out.extend(synthetic(model, &services, "VIRTUAL"));
    }
    out.extend(synthetic(
        "EVERYTHING",
        &every.into_iter().collect::<Vec<_>>(),
        "GENERIC",
    ));
    out.extend(system_entities(
        "controller",
        &full_system(),
        &system_devices(),
    ));
    out
}

fn system_devices() -> Vec<Value> {
    vec![
        json!({"id": "rcc", "roomId": "r1", "deviceServiceIds": ["RoomClimateControl"]}),
        json!({"id": "motion", "roomId": "r1", "deviceServiceIds": ["LatestMotion"]}),
        json!({"id": "air", "roomId": "r1", "deviceServiceIds": ["AirQualityLevel"]}),
    ]
}

/// System state with every source present and every enum-like option in use.
fn full_system() -> SystemStates {
    let contact = json!([{"identifier": "c", "name": "Contact", "roomName": "Room"}]);
    let custom = json!({"ScheduleType": "CUSTOM"});
    let sources = [
        (
            "/doors-windows/openwindows",
            json!({
                "allDoors": contact, "openDoors": contact, "allWindows": contact,
                "openWindows": [], "allOthers": contact, "openOthers": []
            }),
        ),
        (
            "/intrusion/states/system",
            json!({
                "@type": "systemState",
                "armingState": {"state": "SYSTEM_DISARMED"},
                "alarmState": {"incidents": []},
                "activeConfigurationProfile": {"profileId": "0"},
                "securityGapState": {"securityGaps": []}
            }),
        ),
        (
            "/intrusion/profiles",
            json!([{"id": "0"}, {"id": "1"}, {"id": "2"}]),
        ),
        (
            "/messages",
            json!([{"id": "m", "messageCode": {"name": "DEVICE_UNAVAILABLE", "category": "WARNING"}}]),
        ),
        (
            "/information",
            json!({"version": "1.0", "updateState": "NO_UPDATE_AVAILABLE"}),
        ),
        (
            "/schedule/meta",
            json!({"rcc": [
                {"id": "s", "attributeExtensionMap": {"ScheduleType": "SYSTEM"}},
                {"id": "c1", "attributeExtensionMap": custom},
                {"id": "c2", "attributeExtensionMap": custom},
                {"id": "c3", "attributeExtensionMap": custom},
                {"id": "c4", "attributeExtensionMap": custom},
                {"id": "c5", "attributeExtensionMap": custom}
            ]}),
        ),
        (
            "/automation/rules",
            json!([{"id": "rule", "name": "Rule", "enabled": true}]),
        ),
        (
            "/motionlights",
            json!([{"id": "motion", "motionDetectorId": "motion", "enabled": true}]),
        ),
        (
            "/wateralarm",
            json!({"available": true, "state": "ALARM_OFF"}),
        ),
        (
            "/smoke/states/system",
            json!({"systemAvailability": {"available": true}}),
        ),
        ("/heatsurplus/status", json!({"active": false})),
        (
            "/airquality/airpurityguardian",
            json!([{"id": "airPurityGuardian_r1", "enabled": true}]),
        ),
        ("/relay/boiler", json!([])),
        (
            "/climate/temperaturedropservice",
            json!([{"roomId": "r1", "enabled": true}]),
        ),
    ];
    let mut system = SystemStates::new();
    for (path, body) in sources {
        assert!(system.insert_source(path, 200, body), "{path}");
    }
    system
}

#[test]
fn every_system_source_is_covered() {
    let covered: BTreeSet<String> =
        system_entities("controller", &full_system(), &system_devices())
            .into_iter()
            .flat_map(|e| e.sources)
            .collect();
    for source in crate::system_sources() {
        // the boiler relay lists devices only and has no state for an entity
        if source.path != "/relay/boiler" {
            assert!(
                covered.contains(source.path),
                "{} has no entity",
                source.path
            );
        }
    }
}

#[test]
fn every_schema_model_maps_with_unique_ids() {
    let mut by_device: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let all = all_entities();
    assert!(all.len() > 150, "{}", all.len());
    for e in &all {
        assert!(
            by_device
                .entry(&e.device_id)
                .or_default()
                .insert(&e.unique_id),
            "duplicate {}",
            e.unique_id
        );
        assert!(e.unique_id.starts_with(&e.device_id));
    }
    let platforms: BTreeSet<Platform> = all.iter().map(|e| e.platform).collect();
    assert_eq!(platforms.len(), 12, "{platforms:?}");
}

#[test]
fn every_named_entity_has_a_name() {
    for e in all_entities() {
        assert!(
            e.use_device_name
                || e.name.is_some()
                || e.translation_key.is_some()
                || e.device_class.is_some(),
            "{} has no name",
            e.unique_id
        );
        if matches!(e.platform, Platform::Select) || e.device_class.as_deref() == Some("enum") {
            assert!(!e.options.is_empty(), "{}", e.unique_id);
        }
    }
}

#[test]
fn every_entity_has_an_english_object_id() {
    let device = crate::controller_device("controller", None);
    let mut ids = BTreeSet::new();
    for e in all_entities() {
        let id = crate::object_id(&e, &device);
        assert!(id.is_some(), "{} has no object id", e.unique_id);
        ids.extend(id);
    }
    assert!(ids.len() > 50, "{}", ids.len());
}

/// `(path, text)` of every translation an entity needs.
fn required(e: &EntityDescription) -> Vec<String> {
    let Some(key) = &e.translation_key else {
        return Vec::new();
    };
    let prefix = format!("entity.{}.{key}", e.platform.as_str());
    let mut paths = vec![format!("{prefix}.name")];
    for option in &e.options {
        paths.push(format!("{prefix}.state.{option}"));
    }
    if let Features::Event { event_types } = &e.features {
        for t in event_types {
            paths.push(format!("{prefix}.state_attributes.event_type.state.{t}"));
        }
    }
    paths
}

fn leaves(prefix: &str, value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                let path = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                leaves(&path, v, out);
            }
        }
        Value::String(s) => {
            assert!(!s.trim().is_empty(), "{prefix} is empty");
            out.insert(prefix.to_owned());
        }
        other => panic!("{prefix}: unexpected {other}"),
    }
}

#[test]
fn translations_match_the_entities() {
    let mut needed: BTreeSet<String> = all_entities().iter().flat_map(required).collect();
    for key in issue_keys() {
        needed.insert(format!("issues.{key}.title"));
        needed.insert(format!("issues.{key}.description"));
    }
    // Binary sensors without a device class may name their on/off states (else "On"/"Off").
    let mut allowed = needed.clone();
    for e in all_entities() {
        if let (Platform::BinarySensor, None, Some(key)) =
            (e.platform, &e.device_class, &e.translation_key)
        {
            for state in ["on", "off"] {
                allowed.insert(format!("entity.binary_sensor.{key}.state.{state}"));
            }
        }
    }
    for (lang, text) in [("en", EN), ("de", DE)] {
        let json: Value = serde_json::from_str(text).expect("valid json");
        let mut have = BTreeSet::new();
        leaves("", &json, &mut have);
        let missing: Vec<_> = needed.difference(&have).collect();
        let unused: Vec<_> = have.difference(&allowed).collect();
        assert!(missing.is_empty(), "{lang} misses {missing:#?}");
        assert!(unused.is_empty(), "{lang} has unused {unused:#?}");
    }
}
