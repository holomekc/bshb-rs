---
name: bshb-ha-mapping
description: bshb-ha mapping of devices, services and system features to HA entities, values, commands, unique and English entity ids, translations. Read when adding or consuming entities.
---

# bshb-ha mapping (`crates/bshb-ha`)

Pure crate: raw controller JSON in (`serde_json::Value`), HA descriptions out. No I/O, no MQTT, no Python, no dependency on `bshb-model`. The schema is embedded (`include_str!` of `schema/schema.json`, parsed once; unparsable → empty schema, guarded by a test).

## Public API
- `ha_device(device, rooms)` → `HaDevice` (identifier = controller device id; `via_device` = `parentDeviceId` (thermostats → their room climate control), else `rootDeviceId`; `suggested_area` = room name; placeholder names `-RoomClimateControl-` become the room name, others are humanized; `BOSCH` → `Bosch`; serial only if it differs from the id). `controller_device(root_id, information)` (model `SMART_HOME_CONTROLLER`, `sw_version` from `/information.version`). `is_available` = `status == "AVAILABLE"`.
- `entities(device, services)` → `Vec<EntityDescription>` for each id in `deviceServiceIds`; unknown services yield nothing; duplicates by unique id are dropped.
- `scenario_entities(controller_id, scenarios)` (buttons), `user_defined_state_entities(controller_id, states)` (switches, `deleted: true` skipped).
- `ServiceStates` (`for_device`, `insert_service`, `insert`; user-defined states under `user_defined_state_key(id)`, `set_now(epoch ms)`) → `value(entity, states)` → `HaValue`; `expires_at(entity, states)` → when a time-dependent value changes on its own.
- `command(entity, HaCommand)` → `Result<Vec<Command>, CommandError>` (several requests for lights, in order).
- `object_id(entity, device)` → English entity id without domain (below); consumers fill `EntityDescription::object_id` (the mapping knows no device names).
- System layer (`src/system/`): `system_sources`, `SystemStates`, `system_entities`, `attributes`, `repair_issues`, `device_triggers`, `refresh_after` (below).

## Unique ids (stable, never change)
- Device entities: `<device id>_<service id>_<role>`.
- Scenarios: `<controller id>_scenario_<scenario id>`; user-defined states: `<controller id>_userdefinedstate_<id>`.
- `role` is fixed per row; rows sharing service+role differ only in conditions/attributes (test-enforced).

## Entity ids (`object_id.rs`)
HA builds entity ids in its own language (German is in HA's `NATIVE_ENTITY_IDS`), so bridge and integration suggest English ids: slug(device name + English entity name), slug(device name) for the main feature; no area. English name = en translation, else dynamic name, else HA's English device-class name (humanized class, exceptions `pm25` → PM2.5, `aqi`, `*_storage`, binary `battery_charging` → Charging; sensor `enum` has none). Slug = HA's `slugify` (`ü` → `u`, `ß` → `ss`); no slug (non-Latin) → `None`, HA decides. HA keeps ids it registered before.

## Where entities come from
- `spec.rs` `SPECS`: one service field → one entity (`Kind`: `Measure`, `Enum`, `Timestamp`, `OneOf`, `Flag`, `Recent`, `Fault`, `SwitchEnum`, `SwitchFlag`, `Number`, `Select`, `PutButton`, `OperationButton`, `RestButton`), with conditions `When` (`HasField`, `LacksService`, `Models`/`NotModels`, `Profiles`/`NotProfiles`, `Operation` from schema or the live service document). Only HA modelling lives there; API facts are looked up in the schema.
- Composite modules: `climate.rs` (RoomClimateControl), `alarm.rs` (IntrusionDetectionControl), `cover.rs` (ShutterControl), `light.rs` (light models), `event.rs` (Keypad, LatestMotion), `controller.rs`.
- Full coverage table: [references/coverage.md](references/coverage.md).

## Value rules
- Missing/unexpected data → `HaValue::Unknown`; never panic, never guess.
- Numbers may arrive as strings (`"0.500"`) and are parsed.
- Enum options and select options are lowercase wire values (`MODE_SILENT` → `mode_silent`); a value outside `options` → `Unknown`. Options come from the schema, narrowed by a `supported…` state array when the device reports a non-empty one.
- Number min/max/step come from state fields with fallbacks (e.g. `minOffset`/-5).
- `Fault`: on when `faults.entries[].type` matches (any type if the list is empty), at document level or inside the state; a service present without state = no fault.
- `Recent` (motion, 3 min hold): on until timestamp + hold. Needs `set_now`, else `Unknown`; consumers re-evaluate at `expires_at`. No timestamp yet = off, so a restart never fakes motion.
- Smoke: Twinguards have no `Alarm` service; smoke of every detector is the SMOKE_DETECTION_SYSTEM `SurveillanceAlarm` (`ALARM_ON`/`ALARM_MUTED` = on). Plain smoke detectors also keep their own `Alarm` (`PRIMARY_ALARM`).
- `suggested_display_precision: Some(0)` is a display hint, not an integer marker (also used for fractional humidity/energy).
- Naming (`has_entity_name`): `use_device_name` for the device's main feature; else `name` (scenarios), else `translation_key`, else device-class name. `icon` only without device class.

## Command rules
- `PUT …/state` patches always carry the schema `stateType` and only fields that `schema::is_writable` allows: service `writable`, has a `stateType`, field exists and `access != "r"` (`null` counts as writable). Otherwise `CommandError::NotWritable`. Schema flags can be wrong: fields the controller accepts anyway go to `schema::WRITABLE_DESPITE_SCHEMA` (presence simulation `enabled`); a test fails once the schema fixes one.
- Numbers are range-checked against the entity's min/max (`OutOfRange`); integer schema fields get rounded integers.
- Selects accept only offered option keys (`InvalidOption`), mapped back to the raw schema value.
- Operation buttons post `[]`; REST buttons post no body. Unsupported platform/command pairs → `Unsupported`.
- `Command::path()` is relative to `/smarthome`, id segments percent-encoded keeping `:`.

## System layer (`src/system/`, contract in `mod.rs` docs)
Controller-level features beyond device services; entity table in [references/coverage.md](references/coverage.md#system-entities).
- `system_sources()`: REST paths (relative to `/smarthome`) consumers GET at start and after every resubscribe → `SystemStates::insert_source`; 404/403/503/empty = feature absent (no entities). `live` = the controller pushes an event on every change; `live: false` sources (open windows, `/information`, schedule meta, boiler relay, temperature drop, heat surplus) are re-read periodically and right after a command writes them (`bshb-hub`). Inserting `/devices` and `/rooms` adds names to lists.
- Long-poll objects → `SystemStates::apply_event` (returns only a bool; re-read `refresh_after(event)` paths).
- Pseudo service ids `system:<feature>[:<item>]`; unique ids `<device id>_<feature>[_<item id>]_<role>`; room climate extras use `<device id>_RoomClimateControl_<role>`.
- Values via the ordinary `value` (controller: `SystemStates::service_states`; rooms: device states + `merge_into`); `attributes` for `has_attributes` entities. Epoch-ms fields (message `timestamp`, incident `time`) become RFC 3339 UTC (`system::time::rfc3339`, no date crate).
- Commands: always `SystemStates::command`. Switches that PUT a whole resource (automation rules, motion lights, air purity guardians, temperature drop, schedule select) need the current document; plain `command` returns `CommandError::StateUnavailable` for them.
- Messages: categories (INFO, SW_UPDATE, WARNING, ERROR, ALARM) and `messageCode.name` are not enumerated in the schema: constants with a fallback. `repair_issues` = one translated issue per message (placeholders from arguments).
- Shapes: temperature drop keeps `enabled` in `configuration` (older: top level). Unnamed schedules in `/schedule/meta` are common (all SYSTEM, some CUSTOM) → fixed translated option keys.
- Not mappable: boiler (`/relay/boiler` lists device ids only), energy history (`measurementsPage` has no energy/power), geofencing.
- Room entities use room-free translation keys (the climate device is named after the room).

## Translations
`translations/en.json` and `de.json` (also the `issues` of message repairs), for every entity with a `translation_key`: HA layout `entity.<platform>.<translation_key>.name`, `.state.<option>` for enum sensors/selects, `.state_attributes.event_type.state.<type>` for events. `coverage_tests.rs` builds synthetic devices for every schema model (+ virtual devices) and fails on missing **or unused** keys in either language: add/remove keys together with entities. The integration's translation files embed these: run `cargo xtask translations` afterwards (skill `bshb-hass`); `translations::display_name(entity, language)` embeds them for the bridge's entity names.

## Tests and invariants
`spec.rs` tests: every field exists in the schema, writers use writable fields only, used enum values exist, REST buttons hit schema `endpoints`, icons never with device class, enum sensors without unit/state class, every entity has a name. `coverage_tests.rs`: all 11 platforms reachable, unique ids unique. `tests/installation.rs` (sanitized full installation fixture), `tests/commands.rs`, `tests/light_values.rs`.
