//! `/intrusion/states/system` + `/intrusion/profiles` → security gaps, active profile, arming
//! countdown and alarm incidents.

use serde_json::{Map, Value, json};

use super::time::rfc3339;
use super::{
    INTRUSION_PROFILES, INTRUSION_SYSTEM, SystemStates, describe as system_entity, device_name,
    device_room, items, text,
};
use crate::entities::option_key;
use crate::model::{EntityDescription, EventValue, Features, HaValue, Platform, StateClass};
use crate::schema;
use crate::states::{ServiceStates, as_number};

pub(crate) const FEATURE: &str = "intrusion";
const GAPS: &str = "security_gaps";
const GAP: &str = "security_gap";
const PROFILE: &str = "active_profile";
const ARMING: &str = "arming_time_remaining";
const INCIDENT: &str = "alarm_incident";

/// Option keys of the predefined profiles `0`, `1`, `2`; other ids become `profile_<id>`.
const PROFILES: &[(&str, &str)] = &[
    ("0", "full_protection"),
    ("1", "partial_protection"),
    ("2", "individual_protection"),
];

pub(crate) fn describe(controller_id: &str, system: &SystemStates) -> Vec<EntityDescription> {
    if system.get(INTRUSION_SYSTEM).is_none() {
        return Vec::new();
    }
    let entity = |role: &str, platform: Platform, sources: &[&str]| {
        let mut e = system_entity(controller_id, FEATURE, None, role, platform, sources);
        e.translation_key = Some(role.to_owned());
        e
    };
    let mut gaps = entity(GAPS, Platform::Sensor, &[INTRUSION_SYSTEM]);
    gaps.state_class = Some(StateClass::Measurement);
    gaps.suggested_display_precision = Some(0);
    gaps.icon = Some("mdi:shield-alert-outline".to_owned());
    gaps.has_attributes = true;

    let mut gap = entity(GAP, Platform::BinarySensor, &[INTRUSION_SYSTEM]);
    gap.device_class = Some("problem".to_owned());
    gap.has_attributes = true;

    let mut profile = entity(
        PROFILE,
        Platform::Sensor,
        &[INTRUSION_SYSTEM, INTRUSION_PROFILES],
    );
    profile.device_class = Some("enum".to_owned());
    let ids: Vec<&str> = match system.get(INTRUSION_PROFILES) {
        Some(list) => items(Some(list)).filter_map(|p| text(p, "id")).collect(),
        None => PROFILES.iter().map(|(id, _)| *id).collect(),
    };
    let mut options: Vec<String> = ids.into_iter().map(profile_key).collect();
    options.sort();
    options.dedup();
    profile.options = options;

    let mut arming = entity(ARMING, Platform::Sensor, &[INTRUSION_SYSTEM]);
    arming.device_class = Some("duration".to_owned());
    arming.unit = Some("s".to_owned());
    arming.suggested_display_precision = Some(0);

    let mut incident = entity(INCIDENT, Platform::Event, &[INTRUSION_SYSTEM]);
    incident.icon = Some("mdi:shield-alert".to_owned());
    incident.has_attributes = true;
    incident.features = Features::Event {
        event_types: schema::type_enum_values("incident", "type")
            .iter()
            .map(|t| option_key(t))
            .collect(),
    };
    vec![gaps, gap, profile, arming, incident]
}

fn profile_key(id: &str) -> String {
    PROFILES.iter().find(|(p, _)| *p == id).map_or_else(
        || format!("profile_{}", option_key(id)),
        |(_, key)| (*key).to_owned(),
    )
}

fn part<'a>(states: &ServiceStates<'a>, field: &str) -> Option<&'a Value> {
    states
        .get(INTRUSION_SYSTEM)?
        .get(field)
        .filter(|v| !v.is_null())
}

fn gaps<'a>(states: &ServiceStates<'a>) -> Option<Vec<&'a Value>> {
    let list = part(states, "securityGapState")?.get("securityGaps")?;
    list.is_array().then(|| items(Some(list)).collect())
}

/// Incidents of the alarm state (a list, tolerating an object of incidents).
fn incidents<'a>(states: &ServiceStates<'a>) -> Vec<&'a Value> {
    match part(states, "alarmState").and_then(|a| a.get("incidents")) {
        Some(Value::Array(list)) => list.iter().collect(),
        Some(Value::Object(map)) => map.values().collect(),
        _ => Vec::new(),
    }
}

fn latest_incident<'a>(states: &ServiceStates<'a>) -> Option<&'a Value> {
    incidents(states)
        .into_iter()
        .filter(|i| i.get("time").and_then(as_number).is_some())
        .max_by(|a, b| {
            let time = |i: &Value| i.get("time").and_then(as_number).unwrap_or_default();
            time(a).total_cmp(&time(b))
        })
}

pub(crate) fn value(entity: &EntityDescription, states: &ServiceStates) -> Option<HaValue> {
    match entity.role.as_str() {
        GAPS => {
            #[expect(clippy::cast_precision_loss, reason = "small counts")]
            let count = gaps(states)?.len() as f64;
            Some(HaValue::Number(count))
        }
        GAP => gaps(states).map(|g| HaValue::Bool(!g.is_empty())),
        PROFILE => {
            let key = profile_key(text(
                part(states, "activeConfigurationProfile")?,
                "profileId",
            )?);
            entity.options.contains(&key).then_some(HaValue::Text(key))
        }
        ARMING => {
            let arming = part(states, "armingState")?;
            match text(arming, "state")? {
                "SYSTEM_ARMING" => {
                    let millis = arming.get("remainingTimeUntilArmed").and_then(as_number)?;
                    Some(HaValue::Number((millis / 1000.0).round().max(0.0)))
                }
                _ => Some(HaValue::Number(0.0)),
            }
        }
        INCIDENT => {
            let incident = latest_incident(states)?;
            let event_type = option_key(text(incident, "type")?);
            let known = matches!(&entity.features, Features::Event { event_types } if event_types.contains(&event_type));
            let time = incident
                .get("time")
                .map(Value::to_string)
                .unwrap_or_default();
            let id = format!("{}_{time}", text(incident, "id").unwrap_or_default());
            known.then_some(HaValue::Event(EventValue { event_type, id }))
        }
        _ => None,
    }
}

pub(crate) fn attributes(role: &str, states: &ServiceStates) -> Option<Map<String, Value>> {
    let mut out = Map::new();
    match role {
        GAPS | GAP => {
            let list = gaps(states)?
                .into_iter()
                .map(|g| {
                    let device = text(g, "deviceId").unwrap_or_default();
                    json!({
                        "device_id": device,
                        "name": device_name(states, device),
                        "room": device_room(states, device),
                        "type": text(g, "securityGapType").map(option_key),
                    })
                })
                .collect();
            out.insert("gaps".to_owned(), Value::Array(list));
        }
        INCIDENT => {
            let incident = latest_incident(states)?;
            out.insert(
                "type".to_owned(),
                json!(text(incident, "type").map(option_key)),
            );
            out.insert("time".to_owned(), rfc3339(incident.get("time")));
            out.insert("location".to_owned(), json!(text(incident, "location")));
            out.insert(
                "location_id".to_owned(),
                json!(text(incident, "locationId")),
            );
            out.insert(
                "trigger_name".to_owned(),
                json!(text(incident, "triggerName")),
            );
        }
        _ => return None,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system() -> SystemStates {
        let mut s = SystemStates::new();
        s.insert_source(
            INTRUSION_SYSTEM,
            200,
            json!({
                "@type": "systemState",
                "armingState": {"@type": "armingState", "state": "SYSTEM_ARMED"},
                "alarmState": {"@type": "alarmState", "value": "ALARM_OFF", "incidents": [
                    {"@type": "incident", "id": "0", "type": "SYSTEM_DISARMED", "time": 100},
                    {"@type": "incident", "id": "1", "type": "INTRUSION_DETECTED", "time": 300,
                     "location": "Hall", "triggerName": "Front door"},
                    {"@type": "incident", "id": "2", "type": "SYSTEM_ARMED", "time": 200}
                ]},
                "activeConfigurationProfile": {"@type": "activeConfigurationProfile", "profileId": "1"},
                "securityGapState": {"@type": "securityGapState", "securityGaps": [
                    {"@type": "securityGap", "securityGapType": "DEVICE_NOT_REACHABLE", "deviceId": "dev:1"},
                    {"@type": "securityGap", "securityGapType": "OPEN_SHUTTERCONTACT", "deviceId": "dev:2", "deleted": true}
                ]}
            }),
        );
        s.insert_source(
            INTRUSION_PROFILES,
            200,
            json!([{"id": "2"}, {"id": "1"}, {"id": "0"}, {"id": "7"}]),
        );
        s.insert_source(
            "/devices",
            200,
            json!([{"id": "dev:1", "name": "Camera", "roomId": "r1"}]),
        );
        s.insert_source("/rooms", 200, json!([{"id": "r1", "name": "Garden"}]));
        s
    }

    fn entity(s: &SystemStates, role: &str) -> EntityDescription {
        describe("c", s)
            .into_iter()
            .find(|e| e.role == role)
            .expect("entity with role")
    }

    #[test]
    fn entities_need_the_system_state() {
        assert!(describe("c", &SystemStates::new()).is_empty());
        let roles: Vec<String> = describe("c", &system())
            .into_iter()
            .map(|e| e.role)
            .collect();
        assert_eq!(roles, [GAPS, GAP, PROFILE, ARMING, INCIDENT]);
    }

    #[test]
    fn security_gaps() {
        let s = system();
        let states = s.service_states();
        assert_eq!(
            value(&entity(&s, GAPS), &states),
            Some(HaValue::Number(1.0))
        );
        assert_eq!(value(&entity(&s, GAP), &states), Some(HaValue::Bool(true)));
        let attrs = attributes(GAP, &states).unwrap_or_default();
        assert_eq!(
            attrs["gaps"],
            json!([{"device_id": "dev:1", "name": "Camera", "room": "Garden", "type": "device_not_reachable"}])
        );
    }

    #[test]
    fn profiles() {
        let s = system();
        let profile = entity(&s, PROFILE);
        assert_eq!(
            profile.options,
            [
                "full_protection",
                "individual_protection",
                "partial_protection",
                "profile_7"
            ]
        );
        assert_eq!(
            value(&profile, &s.service_states()),
            Some(HaValue::Text("partial_protection".into()))
        );
        // without the profile list the predefined profiles are offered
        let mut bare = SystemStates::new();
        bare.insert_source(INTRUSION_SYSTEM, 200, json!({}));
        assert_eq!(entity(&bare, PROFILE).options.len(), 3);
    }

    #[test]
    fn arming_countdown_in_seconds() {
        let mut s = system();
        let arming = entity(&s, ARMING);
        assert_eq!(
            value(&arming, &s.service_states()),
            Some(HaValue::Number(0.0))
        );
        s.apply_event(&json!({"@type": "armingState", "state": "SYSTEM_ARMING", "remainingTimeUntilArmed": 29559}));
        assert_eq!(
            value(&arming, &s.service_states()),
            Some(HaValue::Number(30.0))
        );
    }

    #[test]
    fn latest_incident_as_event() {
        let s = system();
        let incident = entity(&s, INCIDENT);
        assert!(
            matches!(&incident.features, Features::Event { event_types } if event_types.contains(&"intrusion_detected".to_owned()))
        );
        let states = s.service_states();
        assert_eq!(
            value(&incident, &states),
            Some(HaValue::Event(EventValue {
                event_type: "intrusion_detected".into(),
                id: "1_300".into()
            }))
        );
        let attrs = attributes(INCIDENT, &states).unwrap_or_default();
        assert_eq!(attrs["trigger_name"], "Front door");
        assert_eq!(attrs["location"], "Hall");
        assert_eq!(attrs["time"], "1970-01-01T00:00:00.300Z");
    }
}
