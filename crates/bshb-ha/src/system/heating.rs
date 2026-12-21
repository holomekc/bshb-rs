//! Heating extras: per room climate control the next setpoint and change (from the controller,
//! else the next switch point of the active schedule `/schedule/<device id>`), away mode, the
//! active schedule (`/schedule/meta`) and a temporary temperature; the window-open temperature
//! drop (`/climate/temperaturedropservice`) and heat surplus (`/heatsurplus/status`).

use serde_json::{Value, json};

use super::schedule::{next_switch_point, schedule_path};
use super::time::rfc3339;
use super::{
    HEAT_SURPLUS, SCHEDULE_META, SystemStates, TEMPERATURE_DROP, TIMEZONE,
    describe as system_entity, find, items, require, room_device, text,
};
use crate::command::{check_range, put, unsupported};
use crate::entities::base;
use crate::model::{
    Command, CommandError, EntityDescription, HaCommand, HaValue, Method, Platform, encode_segment,
};
use crate::schema;
use crate::states::ServiceStates;

pub(crate) const SERVICE: &str = "RoomClimateControl";
const NEXT_SETPOINT: &str = "next_setpoint";
const NEXT_CHANGE: &str = "next_change";
const AWAY: &str = "away_mode";
const SCHEDULE: &str = "schedule";
const ROLES: &[&str] = &[NEXT_SETPOINT, NEXT_CHANGE, AWAY, SCHEDULE];

const HEAT_SURPLUS_FEATURE: &str = "heat_surplus";
const DROP_FEATURE: &str = "temperature_drop";

/// Option of an unnamed system schedule; unnamed custom schedules become
/// `custom_schedule_<n>` (translated for `n` up to 5).
const SYSTEM_SCHEDULE: &str = "system_schedule";
const CUSTOM_SCHEDULE: &str = "custom_schedule";

pub(crate) fn handles(entity: &EntityDescription) -> bool {
    entity.service_id == SERVICE && ROLES.contains(&entity.role.as_str())
}

pub(crate) fn has_service(device: &Value, service: &str) -> bool {
    device
        .get("deviceServiceIds")
        .and_then(Value::as_array)
        .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(service)))
}

pub(crate) fn describe(
    controller_id: &str,
    system: &SystemStates,
    devices: &[Value],
) -> Vec<EntityDescription> {
    let mut out = Vec::new();
    for device in devices.iter().filter(|d| has_service(d, SERVICE)) {
        let Some(id) = text(device, "id") else {
            continue;
        };
        let entity = |role: &str, platform: Platform| {
            let mut e = base(id, SERVICE, role, platform);
            e.translation_key = Some(role.to_owned());
            e
        };
        let mut next = entity(NEXT_SETPOINT, Platform::Sensor);
        next.device_class = Some("temperature".to_owned());
        next.unit = Some("°C".to_owned());
        out.push(next);
        let mut change = entity(NEXT_CHANGE, Platform::Sensor);
        change.device_class = Some("timestamp".to_owned());
        change.sources.push(schedule_path(id));
        change.sources.push(TIMEZONE.to_owned());
        out.push(change);
        if schema::has_operation(SERVICE, "startAwayMode")
            && schema::has_operation(SERVICE, "endAwayMode")
        {
            let mut away = entity(AWAY, Platform::Switch);
            away.icon = Some("mdi:home-export-outline".to_owned());
            out.push(away);
        }
        let options: Vec<String> = schedules(system.get(SCHEDULE_META), id)
            .into_iter()
            .map(|(option, _)| option)
            .collect();
        if !options.is_empty() && schema::is_writable(SERVICE, "activeScheduleId") {
            let mut schedule = entity(SCHEDULE, Platform::Select);
            schedule.icon = Some("mdi:calendar-clock".to_owned());
            schedule.options = options;
            schedule.sources.push(SCHEDULE_META.to_owned());
            out.push(schedule);
        }
    }
    if system.get(HEAT_SURPLUS).is_some() {
        let mut e = system_entity(
            controller_id,
            HEAT_SURPLUS_FEATURE,
            None,
            HEAT_SURPLUS_FEATURE,
            Platform::Switch,
            &[HEAT_SURPLUS],
        );
        e.translation_key = Some(HEAT_SURPLUS_FEATURE.to_owned());
        e.icon = Some("mdi:heat-wave".to_owned());
        out.push(e);
    }
    for drop in items(system.get(TEMPERATURE_DROP)) {
        let Some(room) = text(drop, "roomId") else {
            continue;
        };
        let Some(device) = room_device(devices, room, &[SERVICE]) else {
            continue;
        };
        let mut e = system_entity(
            device,
            DROP_FEATURE,
            Some(room),
            DROP_FEATURE,
            Platform::Switch,
            &[TEMPERATURE_DROP],
        );
        e.translation_key = Some(DROP_FEATURE.to_owned());
        e.icon = Some("mdi:window-open-variant".to_owned());
        out.push(e);
    }
    out
}

/// `(option, schedule id)` of the schedules of a room climate control, in controller order.
/// Named schedules use their name (made unique), unnamed system schedules
/// `system_schedule`, unnamed custom ones `custom_schedule_<n>`.
fn schedules(meta: Option<&Value>, device_id: &str) -> Vec<(String, String)> {
    let list = meta
        .and_then(|m| m.get(device_id))
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut out: Vec<(String, String)> = Vec::new();
    let mut unnamed = 0;
    for schedule in list {
        let Some(id) = text(schedule, "id") else {
            continue;
        };
        let name = text(schedule, "name")
            .map(str::trim)
            .filter(|n| !n.is_empty());
        let kind = schedule
            .get("attributeExtensionMap")
            .and_then(|m| text(m, "ScheduleType"));
        let base = match (name, kind) {
            (Some(name), _) => name.to_owned(),
            (None, Some("SYSTEM")) => SYSTEM_SCHEDULE.to_owned(),
            (None, _) => {
                unnamed += 1;
                format!("{CUSTOM_SCHEDULE}_{unnamed}")
            }
        };
        let mut option = base.clone();
        let mut n = 1;
        while out.iter().any(|(o, _)| *o == option) {
            n += 1;
            option = format!("{base} ({n})");
        }
        out.push((option, id.to_owned()));
    }
    out
}

pub(crate) fn value(entity: &EntityDescription, states: &ServiceStates) -> HaValue {
    let value = match entity.role.as_str() {
        // Without a next change (a schedule with one temperature) the setpoint stays.
        NEXT_SETPOINT => states
            .number(SERVICE, "nextSetpointTemperature")
            .or_else(|| states.number(SERVICE, "setpointTemperature"))
            .map(HaValue::Number),
        NEXT_CHANGE => states
            .text(SERVICE, "nextSetPointTemperatureChange")
            .map(str::to_owned)
            .or_else(|| scheduled_change(&entity.device_id, states).and_then(format_millis))
            .map(HaValue::Text),
        AWAY => states.flag(SERVICE, "away").map(HaValue::Bool),
        SCHEDULE => states.text(SERVICE, "activeScheduleId").and_then(|active| {
            schedules(states.get(SCHEDULE_META), &entity.device_id)
                .into_iter()
                .find(|(_, id)| id == active)
                .map(|(option, _)| HaValue::Text(option))
        }),
        _ => None,
    };
    value.unwrap_or(HaValue::Unknown)
}

/// When the next change computed from the schedule passes (then the following switch point is
/// next); `None` when the controller reports the next change itself.
pub(crate) fn expires_at(entity: &EntityDescription, states: &ServiceStates) -> Option<u64> {
    if entity.role != NEXT_CHANGE
        || states
            .text(SERVICE, "nextSetPointTemperatureChange")
            .is_some()
    {
        return None;
    }
    scheduled_change(&entity.device_id, states).and_then(|at| u64::try_from(at).ok())
}

/// The next switch point (milliseconds since the epoch) of the active schedule of a room
/// climate control after the clock of `states`, in the controller's time zone.
/// The next switch point of the active schedule, only while the room follows it (automatic
/// mode, not away).
fn scheduled_change(device_id: &str, states: &ServiceStates) -> Option<i64> {
    let mode = states.text(SERVICE, "operationMode");
    if mode.is_some_and(|m| m != "AUTOMATIC") || states.flag(SERVICE, "away") == Some(true) {
        return None;
    }
    let schedule = states.get(&schedule_path(device_id))?;
    let now = i64::try_from(states.now()?).ok()?;
    let zone = states.text(TIMEZONE, "timeZoneId");
    next_switch_point(schedule, zone, now)
}

fn format_millis(millis: i64) -> Option<String> {
    rfc3339(Some(&Value::from(millis)))
        .as_str()
        .map(str::to_owned)
}

pub(crate) fn command(
    entity: &EntityDescription,
    cmd: &HaCommand,
    system: Option<&SystemStates>,
) -> Result<Vec<Command>, CommandError> {
    let operation = |name: &str| Command::Operation {
        device_id: entity.device_id.clone(),
        service_id: SERVICE.to_owned(),
        operation: name.to_owned(),
        body: Some(json!([])),
    };
    let command = match (entity.role.as_str(), cmd) {
        (AWAY, HaCommand::TurnOn) => operation("startAwayMode"),
        (AWAY, HaCommand::TurnOff) => operation("endAwayMode"),
        (SCHEDULE, HaCommand::SelectOption(option)) => {
            let system = require(entity, system)?;
            let id = schedules(system.get(SCHEDULE_META), &entity.device_id)
                .into_iter()
                .find(|(o, _)| o == option)
                .map(|(_, id)| id)
                .ok_or_else(|| CommandError::InvalidOption(option.clone()))?;
            put(
                &entity.device_id,
                SERVICE,
                &[("activeScheduleId", json!(id))],
            )?
        }
        _ => return Err(unsupported(entity, cmd)),
    };
    Ok(vec![command])
}

/// [`HaCommand::SetTemporaryTemperature`] on a room climate entity: operation
/// `startCustomDuration` with `[temperature, until]`.
pub(crate) fn temporary(
    entity: &EntityDescription,
    cmd: &HaCommand,
) -> Result<Command, CommandError> {
    let HaCommand::SetTemporaryTemperature { temperature, until } = cmd else {
        return Err(unsupported(entity, cmd));
    };
    if !schema::has_operation(SERVICE, "startCustomDuration") {
        return Err(CommandError::NoOperation {
            service: SERVICE.to_owned(),
            operation: "startCustomDuration".to_owned(),
        });
    }
    check_range(*temperature, entity.min, entity.max)?;
    // a date and a time (`YYYY-MM-DDThh:mm…`)
    let well_formed = until.len() >= 16 && until.as_bytes().get(10) == Some(&b'T');
    if !well_formed {
        return Err(CommandError::InvalidOption(until.clone()));
    }
    Ok(Command::Operation {
        device_id: entity.device_id.clone(),
        service_id: SERVICE.to_owned(),
        operation: "startCustomDuration".to_owned(),
        body: Some(json!([temperature, until])),
    })
}

/// The temperature drop document stores `enabled` in `configuration` (current controllers) or
/// at top level.
fn drop_enabled(doc: &Value) -> Option<bool> {
    doc.get("configuration")
        .and_then(|c| c.get("enabled"))
        .or_else(|| doc.get("enabled"))
        .and_then(Value::as_bool)
}

pub(crate) fn item_value(
    feature: &str,
    item: Option<&str>,
    states: &ServiceStates,
) -> Option<HaValue> {
    match feature {
        HEAT_SURPLUS_FEATURE => states
            .get(HEAT_SURPLUS)?
            .get("active")?
            .as_bool()
            .map(HaValue::Bool),
        DROP_FEATURE => {
            drop_enabled(find(states.get(TEMPERATURE_DROP), "roomId", item?)?).map(HaValue::Bool)
        }
        _ => None,
    }
}

pub(crate) fn item_command(
    feature: &str,
    item: Option<&str>,
    entity: &EntityDescription,
    cmd: &HaCommand,
    system: Option<&SystemStates>,
) -> Option<Result<Command, CommandError>> {
    if !matches!(feature, HEAT_SURPLUS_FEATURE | DROP_FEATURE) {
        return None;
    }
    let on = match cmd {
        HaCommand::TurnOn => true,
        HaCommand::TurnOff => false,
        _ => return Some(Err(unsupported(entity, cmd))),
    };
    Some(if feature == HEAT_SURPLUS_FEATURE {
        writable("heatSurplusServiceStatus", "active").map(|()| Command::Rest {
            method: Method::Put,
            path: HEAT_SURPLUS.to_owned(),
            body: Some(json!({"@type": "heatSurplusServiceStatus", "active": on})),
        })
    } else {
        drop_command(item.unwrap_or_default(), on, entity, system)
    })
}

fn drop_command(
    room: &str,
    on: bool,
    entity: &EntityDescription,
    system: Option<&SystemStates>,
) -> Result<Command, CommandError> {
    let system = require(entity, system)?;
    let mut doc = find(system.get(TEMPERATURE_DROP), "roomId", room)
        .cloned()
        .ok_or_else(|| CommandError::StateUnavailable {
            unique_id: entity.unique_id.clone(),
        })?;
    if let Some(config) = doc.get_mut("configuration").and_then(Value::as_object_mut) {
        writable("roomTemperatureDropService", "configuration")?;
        config.insert("enabled".to_owned(), json!(on));
    } else if let Some(map) = doc.as_object_mut() {
        writable("roomTemperatureDropService", "enabled")?;
        map.insert("enabled".to_owned(), json!(on));
    }
    Ok(Command::Rest {
        method: Method::Put,
        path: format!("{TEMPERATURE_DROP}/{}", encode_segment(room)),
        body: Some(doc),
    })
}

/// [`CommandError::NotWritable`] unless the schema allows writing the `@type` field.
pub(crate) fn writable(type_name: &str, field: &str) -> Result<(), CommandError> {
    if schema::is_type_field_writable(type_name, field) {
        Ok(())
    } else {
        Err(CommandError::NotWritable {
            service: type_name.to_owned(),
            field: field.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RCC: &str = "roomClimateControl_hz_1";

    fn devices() -> Vec<Value> {
        vec![
            json!({"id": RCC, "roomId": "hz_1", "deviceServiceIds": ["RoomClimateControl", "TemperatureLevel"]}),
            json!({"id": "plug", "roomId": "hz_1", "deviceServiceIds": ["PowerSwitch"]}),
        ]
    }

    fn system() -> SystemStates {
        let mut s = SystemStates::new();
        s.insert_source(
            SCHEDULE_META,
            200,
            json!({
                RCC: [
                    {"id": "s-away", "name": "Away", "attributeExtensionMap": {"ScheduleType": "CUSTOM"}},
                    {"id": "s-sys", "attributeExtensionMap": {"ScheduleType": "SYSTEM"}},
                    {"id": "s-c1", "attributeExtensionMap": {"ScheduleType": "CUSTOM"}},
                    {"id": "s-away2", "name": "Away"},
                    {"name": "no id"}
                ],
                "plug": [{"id": "s-plug"}]
            }),
        );
        s.insert_source(
            HEAT_SURPLUS,
            200,
            json!({"@type": "heatSurplusServiceStatus", "active": true}),
        );
        s.insert_source(
            TEMPERATURE_DROP,
            200,
            json!([
                {"@type": "roomTemperatureDropService", "roomId": "hz_1", "configuration": {"enabled": true, "dropTemperature": 1.0}},
                {"@type": "roomTemperatureDropService", "roomId": "hz_9", "enabled": false}
            ]),
        );
        s
    }

    fn services() -> Vec<Value> {
        vec![json!({"id": SERVICE, "deviceId": RCC, "state": {
            "@type": "climateControlState", "away": false, "activeScheduleId": "s-c1",
            "nextSetpointTemperature": 21.5, "nextSetPointTemperatureChange": "2026-01-01T06:00:00Z"
        }})]
    }

    fn entity(role: &str) -> EntityDescription {
        describe("c", &system(), &devices())
            .into_iter()
            .find(|e| e.role == role)
            .expect("entity with role")
    }

    #[test]
    fn entities_per_room() {
        let ids: Vec<String> = describe("c", &system(), &devices())
            .into_iter()
            .map(|e| e.unique_id)
            .collect();
        assert_eq!(
            ids,
            [
                "roomClimateControl_hz_1_RoomClimateControl_next_setpoint",
                "roomClimateControl_hz_1_RoomClimateControl_next_change",
                "roomClimateControl_hz_1_RoomClimateControl_away_mode",
                "roomClimateControl_hz_1_RoomClimateControl_schedule",
                "c_heat_surplus_heat_surplus",
                "roomClimateControl_hz_1_temperature_drop_hz_1_temperature_drop",
            ]
        );
        // without schedules, heat surplus or drop service only the device extras remain
        assert_eq!(describe("c", &SystemStates::new(), &devices()).len(), 3);
    }

    #[test]
    fn schedule_options() {
        assert_eq!(
            entity(SCHEDULE).options,
            ["Away", SYSTEM_SCHEDULE, "custom_schedule_1", "Away (2)"]
        );
        assert!(schedules(None, RCC).is_empty());
    }

    #[test]
    fn room_values() {
        let services = services();
        let system = system();
        let mut states = ServiceStates::for_device(RCC, &services);
        system.merge_into(&mut states);
        assert_eq!(
            value(&entity(NEXT_SETPOINT), &states),
            HaValue::Number(21.5)
        );
        assert_eq!(
            value(&entity(NEXT_CHANGE), &states),
            HaValue::Text("2026-01-01T06:00:00Z".into())
        );
        assert_eq!(value(&entity(AWAY), &states), HaValue::Bool(false));
        assert_eq!(
            value(&entity(SCHEDULE), &states),
            HaValue::Text("custom_schedule_1".into())
        );
        let device_only = ServiceStates::for_device(RCC, &services);
        assert_eq!(value(&entity(SCHEDULE), &device_only), HaValue::Unknown);
    }

    #[test]
    fn next_change_from_the_active_schedule() {
        let without_change = vec![json!({"id": SERVICE, "deviceId": RCC, "state": {
            "@type": "climateControlState", "setpointTemperature": 17.0
        }})];
        let mut system = system();
        let schedule = json!({"@type": "scheduleData", "profiles": [
            {"day": "MONDAY", "switchPoints": [{"startTimeMinutes": 0}]},
            {"day": "TUESDAY", "switchPoints": [{"startTimeMinutes": 0}]}
        ]});
        let change = entity(NEXT_CHANGE);
        let path = "/schedule/roomClimateControl_hz_1";
        assert_eq!(change.sources, [SERVICE, path, TIMEZONE]);
        // Monday 11:00 CET → Tuesday 00:00 CET; UTC until the time zone is known
        let now = crate::system::time::parse_millis("2026-12-21T10:00:00Z");
        let read = |system: &SystemStates, now: Option<u64>| {
            let mut states = ServiceStates::for_device(RCC, &without_change);
            system.merge_into(&mut states);
            if let Some(now) = now {
                states.set_now(now);
            }
            (value(&change, &states), expires_at(&change, &states))
        };
        // no schedule document or no clock yet
        assert_eq!(read(&system, now), (HaValue::Unknown, None));
        system.insert_source(path, 200, schedule);
        assert_eq!(read(&system, None), (HaValue::Unknown, None));
        assert_eq!(
            read(&system, now).0,
            HaValue::Text("2026-12-22T00:00:00Z".into())
        );
        system.insert_source(TIMEZONE, 200, json!({"timeZoneId": "Europe/Berlin"}));
        let at = crate::system::time::parse_millis("2026-12-21T23:00:00Z");
        assert_eq!(
            read(&system, now),
            (HaValue::Text("2026-12-21T23:00:00Z".into()), at)
        );
        // the controller's own next change wins and changes only with new data
        let with_change = services();
        let mut states = ServiceStates::for_device(RCC, &with_change);
        system.merge_into(&mut states);
        states.set_now(now.expect("time"));
        assert_eq!(
            value(&change, &states),
            HaValue::Text("2026-01-01T06:00:00Z".into())
        );
        assert_eq!(expires_at(&change, &states), None);
    }

    #[test]
    fn no_scheduled_change_outside_automatic_mode() {
        let mut system = system();
        system.insert_source(
            "/schedule/roomClimateControl_hz_1",
            200,
            json!({"profiles": [{"day": "MONDAY", "switchPoints": [{"startTimeMinutes": 0}]}]}),
        );
        let now = crate::system::time::parse_millis("2026-12-21T10:00:00Z").expect("time");
        for (mode, away, scheduled) in [
            ("AUTOMATIC", false, true),
            ("MANUAL", false, false),
            ("OFF", false, false),
            ("AUTOMATIC", true, false),
        ] {
            let services = vec![json!({"id": SERVICE, "deviceId": RCC, "state": {
                "@type": "climateControlState", "operationMode": mode, "away": away
            }})];
            let mut states = ServiceStates::for_device(RCC, &services);
            system.merge_into(&mut states);
            states.set_now(now);
            let value = value(&entity(NEXT_CHANGE), &states);
            assert_eq!(value != HaValue::Unknown, scheduled, "{mode} away={away}");
        }
    }

    #[test]
    fn next_setpoint_without_a_change_is_the_current_one() {
        // A schedule without switch points (one temperature all week) has no next change.
        let services = vec![json!({"id": SERVICE, "deviceId": RCC, "state": {
            "@type": "climateControlState", "setpointTemperature": 17.0
        }})];
        let states = ServiceStates::for_device(RCC, &services);
        assert_eq!(
            value(&entity(NEXT_SETPOINT), &states),
            HaValue::Number(17.0)
        );
    }

    #[test]
    fn room_commands() {
        let away = command(&entity(AWAY), &HaCommand::TurnOn, None).expect("away");
        assert_eq!(
            away,
            [Command::Operation {
                device_id: RCC.into(),
                service_id: SERVICE.into(),
                operation: "startAwayMode".into(),
                body: Some(json!([])),
            }]
        );
        let schedule = entity(SCHEDULE);
        let select = HaCommand::SelectOption("Away (2)".into());
        assert_eq!(
            command(&schedule, &select, None),
            Err(CommandError::StateUnavailable {
                unique_id: schedule.unique_id.clone()
            })
        );
        let put = command(&schedule, &select, Some(&system())).expect("select");
        assert_eq!(
            put[0].body(),
            Some(&json!({"@type": "climateControlState", "activeScheduleId": "s-away2"}))
        );
        assert_eq!(
            command(
                &schedule,
                &HaCommand::SelectOption("nope".into()),
                Some(&system())
            ),
            Err(CommandError::InvalidOption("nope".into()))
        );
    }

    #[test]
    fn temporary_temperature() {
        let mut climate = base(RCC, SERVICE, "climate", Platform::Climate);
        climate.min = Some(5.0);
        climate.max = Some(30.0);
        let cmd = |t: f64, until: &str| HaCommand::SetTemporaryTemperature {
            temperature: t,
            until: until.into(),
        };
        let ok = temporary(&climate, &cmd(22.5, "2026-12-21T18:00:00+01:00")).expect("temporary");
        assert_eq!(
            ok.path(),
            "/devices/roomClimateControl_hz_1/services/RoomClimateControl/operation/startCustomDuration"
        );
        assert_eq!(ok.body(), Some(&json!([22.5, "2026-12-21T18:00:00+01:00"])));
        assert!(matches!(
            temporary(&climate, &cmd(40.0, "2026-12-21T18:00:00+01:00")),
            Err(CommandError::OutOfRange { .. })
        ));
        assert!(matches!(
            temporary(&climate, &cmd(20.0, "in an hour")),
            Err(CommandError::InvalidOption(_))
        ));
        assert!(temporary(&climate, &HaCommand::TurnOn).is_err());
    }

    #[test]
    fn heat_surplus_and_temperature_drop() {
        let system = system();
        let states = system.service_states();
        assert_eq!(
            item_value(HEAT_SURPLUS_FEATURE, None, &states),
            Some(HaValue::Bool(true))
        );
        assert_eq!(
            item_value(DROP_FEATURE, Some("hz_1"), &states),
            Some(HaValue::Bool(true))
        );
        assert_eq!(
            item_value(DROP_FEATURE, Some("hz_9"), &states),
            Some(HaValue::Bool(false))
        );
        assert_eq!(item_value("other", None, &states), None);

        let surplus = entity(HEAT_SURPLUS_FEATURE);
        let off = item_command(
            HEAT_SURPLUS_FEATURE,
            None,
            &surplus,
            &HaCommand::TurnOff,
            None,
        )
        .expect("handled")
        .expect("command");
        assert_eq!(
            off.body(),
            Some(&json!({"@type": "heatSurplusServiceStatus", "active": false}))
        );
        assert!(schema::has_endpoint("PUT", &off.path()));

        let drop = entity(DROP_FEATURE);
        let cmd = item_command(
            DROP_FEATURE,
            Some("hz_1"),
            &drop,
            &HaCommand::TurnOff,
            Some(&system),
        )
        .expect("handled")
        .expect("command");
        assert_eq!(cmd.path(), "/climate/temperaturedropservice/hz_1");
        assert_eq!(
            cmd.body().map(|b| &b["configuration"]),
            Some(&json!({"enabled": false, "dropTemperature": 1.0}))
        );
        assert!(schema::has_endpoint(
            "PUT",
            "/climate/temperaturedropservice/{id}"
        ));
        let top = item_command(
            DROP_FEATURE,
            Some("hz_9"),
            &drop,
            &HaCommand::TurnOn,
            Some(&system),
        )
        .expect("handled")
        .expect("command");
        assert_eq!(top.body().map(|b| &b["enabled"]), Some(&json!(true)));
        assert!(matches!(
            item_command(DROP_FEATURE, Some("hz_1"), &drop, &HaCommand::TurnOn, None),
            Some(Err(CommandError::StateUnavailable { .. }))
        ));
        assert!(item_command("automation_rule", None, &drop, &HaCommand::TurnOn, None).is_none());
    }
}
