---
name: bshb-ha-mapping
description: bshb-ha mapping of controller devices/services to Home Assistant entities, values, commands, unique ids and translations. Read when adding entities or consuming the mapping (bridge, integration).
---

# bshb-ha mapping (`crates/bshb-ha`)

Pure crate: raw controller JSON in (`serde_json::Value`), HA descriptions out. No I/O, no MQTT, no Python, no dependency on `bshb-model`. The schema is embedded (`include_str!` of `schema/schema.json`, parsed once; unparsable → empty schema, guarded by a test).

## Public API
- `ha_device(device, rooms)` → `HaDevice` (identifier = controller device id; `via_device` = `rootDeviceId`; `suggested_area` = room name; placeholder names `-RoomClimateControl-` become the room name, others are humanized; `BOSCH` → `Bosch`; serial only if it differs from the id). `controller_device(root_id, information)` (model `SMART_HOME_CONTROLLER`, `sw_version` from `/information.version`). `is_available` = `status == "AVAILABLE"`.
- `entities(device, services)` → `Vec<EntityDescription>` for each id in `deviceServiceIds`; unknown services yield nothing; duplicates by unique id are dropped.
- `scenario_entities(controller_id, scenarios)` (buttons), `user_defined_state_entities(controller_id, states)` (switches, `deleted: true` skipped).
- `ServiceStates` (`for_device`, `insert_service`, `insert`; user-defined states under `user_defined_state_key(id)`) → `value(entity, states)` → `HaValue`.
- `command(entity, HaCommand)` → `Result<Vec<Command>, CommandError>` (several requests for lights, in order).

## Unique ids (stable, never change)
- Device entities: `<device id>_<service id>_<role>`.
- Scenarios: `<controller id>_scenario_<scenario id>`; user-defined states: `<controller id>_userdefinedstate_<id>`.
- `role` is fixed per row; rows sharing service+role differ only in conditions/attributes (test-enforced).

## Where entities come from
- `spec.rs` `SPECS`: one service field → one entity (`Kind`: `Measure`, `Enum`, `Timestamp`, `OneOf`, `Flag`, `Fault`, `SwitchEnum`, `SwitchFlag`, `Number`, `Select`, `PutButton`, `OperationButton`, `RestButton`), with conditions `When` (`HasField`, `LacksService`, `Models`/`NotModels`, `Profiles`/`NotProfiles`, `Operation` from schema or the live service document). Only HA modelling lives there; API facts are looked up in the schema.
- Composite modules: `climate.rs` (RoomClimateControl), `alarm.rs` (IntrusionDetectionControl), `cover.rs` (ShutterControl), `light.rs` (light models), `event.rs` (Keypad, LatestMotion), `controller.rs`.
- Full coverage table: [references/coverage.md](references/coverage.md).

## Value rules
- Missing/unexpected data → `HaValue::Unknown`; never panic, never guess.
- Numbers may arrive as strings (`"0.500"`) and are parsed.
- Enum options and select options are lowercase wire values (`MODE_SILENT` → `mode_silent`); a value outside `options` → `Unknown`. Options come from the schema, narrowed by a `supported…` state array when the device reports a non-empty one.
- Number min/max/step come from state fields with fallbacks (e.g. `minOffset`/-5).
- `Fault`: on when `faults.entries[].type` matches (any type if the list is empty), at document level or inside the state; a service present without state = no fault.
- Naming (`has_entity_name`): `use_device_name` for the device's main feature; else `name` (scenarios), else `translation_key`, else device-class name. `icon` only without device class.

## Command rules
- `PUT …/state` patches always carry the schema `stateType` and only fields that `schema::is_writable` allows: service `writable`, has a `stateType`, field exists and `access != "r"` (`null` counts as writable). Otherwise `CommandError::NotWritable`.
- Numbers are range-checked against the entity's min/max (`OutOfRange`); integer schema fields get rounded integers.
- Selects accept only offered option keys (`InvalidOption`), mapped back to the raw schema value.
- Operation buttons post `[]`; REST buttons post no body. Unsupported platform/command pairs → `Unsupported`.
- `Command::path()` is relative to `/smarthome`, id segments percent-encoded keeping `:`.

## Translations
`translations/en.json` and `de.json`, for every entity with a `translation_key`: HA layout `entity.<platform>.<translation_key>.name`, `.state.<option>` for enum sensors/selects, `.state_attributes.event_type.state.<type>` for events. `coverage_tests.rs` builds synthetic devices for every schema model (+ virtual devices) and fails on missing **or unused** keys in either language: add/remove keys together with entities. The integration's translation files embed these: run `cargo xtask translations` afterwards (skill `bshb-hass`); `translations::display_name(entity, language)` embeds them for the bridge's entity names.

## Tests and invariants
`spec.rs` tests: every field exists in the schema, writers use writable fields only, used enum values exist, REST buttons hit schema `endpoints`, icons never with device class, enum sensors without unit/state class, every entity has a name. `coverage_tests.rs`: all 11 platforms reachable, unique ids unique. `tests/installation.rs` (sanitized full installation fixture), `tests/commands.rs`, `tests/light_values.rs`.
