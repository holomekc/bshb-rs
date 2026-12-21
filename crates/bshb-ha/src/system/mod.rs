//! System layer: controller-level features beyond device services (open doors and windows,
//! security gaps, messages, software update, automations, heating extras, …).
//!
//! # Contract
//! 1. Read every [`system_sources`] path (at start and after every resubscribe) and pass the
//!    response to [`SystemStates::insert_source`]; `404`/`403`/`503`/an empty body mark the
//!    feature as absent. Optionally also insert `/devices` and `/rooms`: lists then carry
//!    device and room names.
//!    Read the per-device [`device_sources`] (active room climate schedules) the same way;
//!    they depend on `/devices`.
//! 2. Pass every long-poll result object to [`SystemStates::apply_event`]; re-read the paths
//!    of [`refresh_after`] and [`device_source_after`] for that event. Sources that are not
//!    [`SystemSource::live`] and all device sources should also be re-read periodically.
//!    Time-dependent values (the next scheduled change) need the clock
//!    ([`ServiceStates::set_now`]); [`expires_at`](crate::expires_at) tells when to re-evaluate.
//! 3. [`system_entities`] describes the entities (re-run it when a source changes: items such
//!    as automation rules come and go). Values come from the ordinary [`value`](crate::value):
//!    controller entities with [`SystemStates::service_states`], room entities with the
//!    device's [`ServiceStates`] extended by [`SystemStates::merge_into`].
//!    [`attributes`] adds extra state attributes where
//!    [`EntityDescription::has_attributes`] is set.
//! 4. Commands: [`SystemStates::command`] handles every entity. [`command`](crate::command)
//!    also works, except for switches that rewrite a controller resource (automation rules,
//!    motion lights, air purity guardians, temperature drop, schedules): those
//!    return [`CommandError::StateUnavailable`] there.
//!
//! Unique ids: `<device id>_<feature>_<role>`, or `<device id>_<feature>_<item id>_<role>`
//! for one entity per item (e.g. automation rules). Room climate extras use the device format
//! `<device id>_RoomClimateControl_<role>`.

mod alarms;
mod automation;
mod doors_windows;
mod heating;
mod intrusion;
mod messages;
mod schedule;
mod software;
mod states;
pub(crate) mod time;
mod triggers;

use serde_json::{Map, Value};

use crate::command::unsupported;
use crate::entities::base;
use crate::model::{Command, CommandError, EntityDescription, HaCommand, HaValue, Platform};
use crate::states::ServiceStates;

pub(crate) use heating::temporary;
pub use messages::{IssueSeverity, RepairIssue, repair_issues};
pub use schedule::{device_source_after, device_sources};
pub use states::{SystemStates, refresh_after};
pub use triggers::{DeviceTrigger, device_triggers};

#[cfg(test)]
pub(crate) use messages::issue_keys;

/// A REST resource (GET, relative to `/smarthome`) the system layer reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemSource {
    pub path: &'static str,
    /// Long-poll events keep it current; otherwise re-read it periodically.
    pub live: bool,
}

const fn source(path: &'static str, live: bool) -> SystemSource {
    SystemSource { path, live }
}

pub(crate) const OPEN_WINDOWS: &str = "/doors-windows/openwindows";
pub(crate) const INTRUSION_SYSTEM: &str = "/intrusion/states/system";
pub(crate) const INTRUSION_PROFILES: &str = "/intrusion/profiles";
pub(crate) const MESSAGES: &str = "/messages";
pub(crate) const INFORMATION: &str = "/information";
pub(crate) const SCHEDULE_META: &str = "/schedule/meta";
pub(crate) const AUTOMATION_RULES: &str = "/automation/rules";
pub(crate) const MOTION_LIGHTS: &str = "/motionlights";
pub(crate) const WATER_ALARM: &str = "/wateralarm";
pub(crate) const SMOKE_SYSTEM: &str = "/smoke/states/system";
pub(crate) const HEAT_SURPLUS: &str = "/heatsurplus/status";
pub(crate) const AIR_PURITY_GUARDIAN: &str = "/airquality/airpurityguardian";
pub(crate) const BOILER_RELAY: &str = "/relay/boiler";
pub(crate) const TEMPERATURE_DROP: &str = "/climate/temperaturedropservice";
/// The controller's IANA time zone (`timeZoneId`), for schedule switch points.
pub(crate) const TIMEZONE: &str = "/configuration/timezone";
/// Optional name sources (consumers read them anyway).
pub(crate) const DEVICES: &str = "/devices";
pub(crate) const ROOMS: &str = "/rooms";

const SOURCES: &[SystemSource] = &[
    source(OPEN_WINDOWS, false),
    source(INTRUSION_SYSTEM, true),
    source(INTRUSION_PROFILES, true),
    source(MESSAGES, true),
    source(INFORMATION, false),
    source(SCHEDULE_META, false),
    source(AUTOMATION_RULES, true),
    source(MOTION_LIGHTS, true),
    source(WATER_ALARM, true),
    source(SMOKE_SYSTEM, true),
    source(HEAT_SURPLUS, false),
    source(AIR_PURITY_GUARDIAN, true),
    source(BOILER_RELAY, false),
    source(TEMPERATURE_DROP, false),
    source(TIMEZONE, false),
];

/// The REST resources the system layer reads (see the module docs).
pub fn system_sources() -> &'static [SystemSource] {
    SOURCES
}

/// Prefix of the pseudo service ids of system entities: `system:<feature>[:<item id>]`.
const PREFIX: &str = "system:";

/// Pseudo service id of a system entity.
pub(crate) fn service_id(feature: &str, item: Option<&str>) -> String {
    match item {
        Some(item) => format!("{PREFIX}{feature}:{item}"),
        None => format!("{PREFIX}{feature}"),
    }
}

/// `(feature, item id)` of a pseudo service id.
fn parse(service_id: &str) -> Option<(&str, Option<&str>)> {
    let rest = service_id.strip_prefix(PREFIX)?;
    Some(match rest.split_once(':') {
        Some((feature, item)) => (feature, Some(item)),
        None => (rest, None),
    })
}

/// A system entity with defaults, sourced from `sources`.
pub(crate) fn describe(
    device_id: &str,
    feature: &str,
    item: Option<&str>,
    role: &str,
    platform: Platform,
    sources: &[&str],
) -> EntityDescription {
    let mut e = base(device_id, &service_id(feature, item), role, platform);
    e.unique_id = match item {
        Some(item) if item != device_id => format!("{device_id}_{feature}_{item}_{role}"),
        _ => format!("{device_id}_{feature}_{role}"),
    };
    e.sources = sources.iter().map(|s| (*s).to_owned()).collect();
    e
}

/// Entity descriptions of the system layer. `controller_id` is the controller's root device
/// id; `devices` (`/devices`) attach room features to their devices (room climate controls,
/// motion detectors, air quality sensors).
pub fn system_entities(
    controller_id: &str,
    system: &SystemStates,
    devices: &[Value],
) -> Vec<EntityDescription> {
    let mut out = Vec::new();
    out.extend(software::describe(controller_id, system));
    out.extend(doors_windows::describe(controller_id, system));
    out.extend(intrusion::describe(controller_id, system));
    out.extend(alarms::describe(controller_id, system));
    out.extend(messages::describe(controller_id, system));
    out.extend(heating::describe(controller_id, system, devices));
    out.extend(automation::describe(controller_id, system, devices));
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|e| seen.insert(e.unique_id.clone()));
    out
}

/// Whether `entity` belongs to the system layer.
pub(crate) fn handles(entity: &EntityDescription) -> bool {
    parse(&entity.service_id).is_some() || heating::handles(entity)
}

/// Value of a system entity; [`HaValue::Unknown`] for anything else.
pub(crate) fn value(entity: &EntityDescription, states: &ServiceStates) -> HaValue {
    if heating::handles(entity) {
        return heating::value(entity, states);
    }
    let Some((feature, item)) = parse(&entity.service_id) else {
        return HaValue::Unknown;
    };
    let role = entity.role.as_str();
    let value = match feature {
        software::FEATURE => software::value(role, states),
        doors_windows::FEATURE => doors_windows::value(role, states),
        intrusion::FEATURE => intrusion::value(entity, states),
        alarms::SMOKE | alarms::WATER => alarms::value(entity, states),
        messages::FEATURE => messages::value(entity, states),
        _ => heating::item_value(feature, item, states)
            .or_else(|| automation::value(feature, item, states)),
    };
    value.unwrap_or(HaValue::Unknown)
}

/// When a time-dependent value of a system entity changes on its own (see
/// [`expires_at`](crate::expires_at)).
pub(crate) fn expires_at(entity: &EntityDescription, states: &ServiceStates) -> Option<u64> {
    if heating::handles(entity) {
        heating::expires_at(entity, states)
    } else {
        None
    }
}

/// Extra state attributes of `entity` (empty when it has none).
pub fn attributes(entity: &EntityDescription, states: &ServiceStates) -> Map<String, Value> {
    let Some((feature, _)) = parse(&entity.service_id) else {
        return Map::new();
    };
    let role = entity.role.as_str();
    match feature {
        doors_windows::FEATURE => doors_windows::attributes(role, states),
        intrusion::FEATURE => intrusion::attributes(role, states),
        messages::FEATURE => messages::attributes(role, states),
        _ => None,
    }
    .unwrap_or_default()
}

/// Requests for a command on a system entity. `system` is needed where a controller
/// resource is rewritten as a whole.
pub(crate) fn command(
    entity: &EntityDescription,
    cmd: &HaCommand,
    system: Option<&SystemStates>,
) -> Result<Vec<Command>, CommandError> {
    if heating::handles(entity) {
        return heating::command(entity, cmd, system);
    }
    let Some((feature, item)) = parse(&entity.service_id) else {
        return Err(unsupported(entity, cmd));
    };
    let result = match feature {
        software::FEATURE => software::command(entity, cmd),
        alarms::SMOKE | alarms::WATER => alarms::command(entity, cmd),
        _ => heating::item_command(feature, item, entity, cmd, system)
            .or_else(|| automation::command(feature, item, entity, cmd, system))
            .unwrap_or_else(|| Err(unsupported(entity, cmd))),
    };
    result.map(|c| vec![c])
}

/// `system` or [`CommandError::StateUnavailable`].
fn require<'a>(
    entity: &EntityDescription,
    system: Option<&'a SystemStates>,
) -> Result<&'a SystemStates, CommandError> {
    system.ok_or_else(|| CommandError::StateUnavailable {
        unique_id: entity.unique_id.clone(),
    })
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// Items of a list document (non-lists yield nothing), skipping `deleted: true`.
fn items(list: Option<&Value>) -> impl Iterator<Item = &Value> {
    list.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item.get("deleted").and_then(Value::as_bool) != Some(true))
}

/// The item of a list document whose `key` equals `id`.
fn find<'a>(list: Option<&'a Value>, key: &str, id: &str) -> Option<&'a Value> {
    items(list).find(|item| text(item, key) == Some(id))
}

/// Name of a device from an inserted `/devices` document.
fn device_name<'a>(states: &ServiceStates<'a>, device_id: &str) -> Option<&'a str> {
    find(states.get(DEVICES), "id", device_id).and_then(|d| text(d, "name"))
}

/// Name of the room of a device from inserted `/devices` and `/rooms` documents.
fn device_room<'a>(states: &ServiceStates<'a>, device_id: &str) -> Option<&'a str> {
    let room = find(states.get(DEVICES), "id", device_id).and_then(|d| text(d, "roomId"))?;
    find(states.get(ROOMS), "id", room).and_then(|r| text(r, "name"))
}

/// A device of `devices` in `room_id` offering one of `services` (in preference order).
fn room_device<'a>(devices: &'a [Value], room_id: &str, services: &[&str]) -> Option<&'a str> {
    services.iter().find_map(|service| {
        devices
            .iter()
            .filter(|d| text(d, "roomId") == Some(room_id))
            .find(|d| {
                d.get("deviceServiceIds")
                    .and_then(Value::as_array)
                    .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(service)))
            })
            .and_then(|d| text(d, "id"))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn sources_are_known_get_endpoints() {
        for s in system_sources() {
            assert!(crate::schema::has_endpoint("GET", s.path), "{}", s.path);
        }
        assert_eq!(system_sources().len(), 15);
        assert!(system_sources().contains(&source(TIMEZONE, false)));
    }

    #[test]
    fn service_ids_round_trip() {
        assert_eq!(
            parse(&service_id("messages", None)),
            Some(("messages", None))
        );
        let id = service_id("motion_light", Some("hdm:ZigBee:1"));
        assert_eq!(parse(&id), Some(("motion_light", Some("hdm:ZigBee:1"))));
        assert_eq!(parse("RoomClimateControl"), None);
    }

    #[test]
    fn unique_ids_skip_items_equal_to_the_device() {
        let a = describe(
            "c",
            "automation_rule",
            Some("r1"),
            "automation_rule",
            Platform::Switch,
            &[],
        );
        assert_eq!(a.unique_id, "c_automation_rule_r1_automation_rule");
        let b = describe(
            "d",
            "motion_light",
            Some("d"),
            "motion_light",
            Platform::Switch,
            &[],
        );
        assert_eq!(b.unique_id, "d_motion_light_motion_light");
        let c = describe(
            "c",
            "messages",
            None,
            "messages",
            Platform::Sensor,
            &["/messages"],
        );
        assert_eq!(c.unique_id, "c_messages_messages");
        assert_eq!(c.sources, ["/messages"]);
    }

    #[test]
    fn room_devices_by_service_preference() {
        let devices = vec![
            json!({"id": "rcc", "roomId": "hz_1", "deviceServiceIds": ["RoomClimateControl"]}),
            json!({"id": "tw", "roomId": "hz_1", "deviceServiceIds": ["AirQualityLevel"]}),
            json!({"id": "x", "roomId": "hz_2", "deviceServiceIds": ["AirQualityLevel"]}),
        ];
        assert_eq!(
            room_device(&devices, "hz_1", &["AirQualityLevel", "RoomClimateControl"]),
            Some("tw")
        );
        assert_eq!(
            room_device(&devices, "hz_1", &["RoomClimateControl"]),
            Some("rcc")
        );
        assert_eq!(room_device(&devices, "hz_3", &["RoomClimateControl"]), None);
    }

    #[test]
    fn counts_are_whole_numbers() {
        let mut system = SystemStates::new();
        let entry = json!([{"identifier": "x", "name": "x"}]);
        system.insert_source(
            OPEN_WINDOWS,
            200,
            json!({"allDoors": entry, "allWindows": entry, "allOthers": entry}),
        );
        system.insert_source(INTRUSION_SYSTEM, 200, json!({"@type": "systemState"}));
        system.insert_source(MESSAGES, 200, json!([]));
        let entities = system_entities("c", &system, &[]);
        let counts = [
            "open_doors",
            "open_windows",
            "open_others",
            "security_gaps",
            "messages",
            "arming_time_remaining",
        ];
        for role in counts {
            let e = entities.iter().find(|e| e.role == role);
            assert_eq!(
                e.and_then(|e| e.suggested_display_precision),
                Some(0),
                "{role}"
            );
        }
    }

    /// Room features sit on devices named after their room (room climate controls) or placed
    /// in it: Home Assistant prefixes the device name, so the entity name must not repeat it.
    #[test]
    fn room_entities_do_not_repeat_the_room() {
        use crate::translations::{Language, display_name};
        let rcc = "roomClimateControl_hz_1";
        let devices = vec![
            json!({"id": rcc, "name": "Living room", "roomId": "hz_1", "deviceServiceIds": ["RoomClimateControl"]}),
            json!({"id": "motion", "name": "Living room", "roomId": "hz_1", "deviceServiceIds": ["LatestMotion"]}),
            json!({"id": "twinguard", "name": "Living room", "roomId": "hz_1", "deviceServiceIds": ["AirQualityLevel"]}),
        ];
        let mut system = SystemStates::new();
        system.insert_source(
            SCHEDULE_META,
            200,
            json!({rcc: [{"id": "s1", "name": "Living room"}]}),
        );
        system.insert_source(
            TEMPERATURE_DROP,
            200,
            json!([{"@type": "roomTemperatureDropService", "roomId": "hz_1", "name": "Living room", "enabled": true}]),
        );
        system.insert_source(
            MOTION_LIGHTS,
            200,
            json!([{"@type": "motionlight", "id": "motion", "motionDetectorId": "motion", "name": "Living room", "enabled": true}]),
        );
        system.insert_source(
            AIR_PURITY_GUARDIAN,
            200,
            json!([{"@type": "airPurityGuardian", "id": "airPurityGuardian_hz_1", "name": "Living room", "enabled": true}]),
        );
        let room: Vec<EntityDescription> = system_entities("c", &system, &devices)
            .into_iter()
            .filter(|e| e.device_id != "c")
            .collect();
        let roles: Vec<&str> = room.iter().map(|e| e.role.as_str()).collect();
        for role in [
            "next_setpoint",
            "next_change",
            "away_mode",
            "schedule",
            "temperature_drop",
            "motion_light",
            "air_purity_guardian",
        ] {
            assert!(roles.contains(&role), "{role} missing in {roles:?}");
        }
        for e in &room {
            assert_eq!(e.name, None, "{}", e.unique_id);
            assert!(e.translation_key.is_some(), "{}", e.unique_id);
            for language in Language::ALL {
                let name = display_name(e, language).unwrap_or_default();
                assert!(!name.is_empty(), "{}", e.unique_id);
                assert!(!name.contains("Living room"), "{}: {name}", e.unique_id);
            }
        }
    }

    #[test]
    fn items_skip_deleted_and_non_lists() {
        let list = json!([{"id": "a"}, {"id": "b", "deleted": true}]);
        assert_eq!(items(Some(&list)).count(), 1);
        assert_eq!(items(Some(&json!({"id": "a"}))).count(), 0);
        assert!(find(Some(&list), "id", "b").is_none());
        assert!(find(Some(&list), "id", "a").is_some());
    }
}
