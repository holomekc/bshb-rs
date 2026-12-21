---
name: bshb-architecture
description: Crates, data flow and invariants of bshb-rs; tolerant decoding and the schema codegen of bshb-model. Read before changes across crates, to bshb-model, xtask or schema/schema.json.
---

# bshb-rs architecture

## Crates
| Crate | Role | Depends on |
|---|---|---|
| `bshb-model` | Pure typed models of the controller API. Service states and other `@type` objects are generated from `schema/schema.json`; `Device`, `Room`, `Message`, `Scenario`, `ServiceData`, `Event` are hand-written. | serde only |
| `xtask` | `cargo xtask codegen [--check]` writes/compares `crates/bshb-model/src/generated/`. | - |
| `bosch-smart-home-bridge` | Async client: certificates, pairing, mTLS REST, long polling. Responses decode into any serde type (usually `serde_json::Value`). Skill `bshb-client`. | no workspace crate |
| `bshb-ha` | Pure mapping JSON documents → HA device/entity descriptions, values, commands, translations. Embeds the schema itself. Skill `bshb-ha-mapping`. | no workspace crate |
| `bshb-mqtt` | Bridge daemon + Docker image: HA MQTT discovery/state/command topics. Skill `bshb-mqtt`. | `bshb-hub`, `bshb-ha` |
| `bshb-hub` | The one controller runtime (bridge and wheel): cached documents + system sources, snapshot, update stream, commands, `testing` fake. Skill `bshb-hass`. | client, `bshb-ha` |
| `bshb-py` | PyO3 abi3 wheel, Python package `bshb`, over `bshb-hub`. Skill `bshb-hass`. | `bshb-hub` |
| `custom_components/bshb` | Native HA integration (domain `bshb`, Python), uses the `bshb` wheel. Skill `bshb-hass`. | `bshb` wheel |

`xtask` also runs `cargo xtask translations [--check]` (integration translation files, skill `bshb-hass`).

## Data flow
1. `bshb-hub` reads `/devices`, `/services`, `/rooms`, `/scenarios`, `/userdefinedstates`, `/information` plus `bshb_ha::system_sources()` and streams long-poll events (`PollItem::Event(Value)`).
2. `bshb-hub::Installation` keeps the latest documents and feeds them to `bshb-ha` (`ha_device`, `entities`, `ServiceStates`, `SystemStates`, `value`), adds what the pure mapping cannot know (the clock for time-dependent values, English `object_id`s from device names, parents-first device order); bridge and wheel only consume the hub.
3. An HA command (MQTT `set` topic or integration entity) → `Hub::command` → `bshb-ha` (`SystemStates::command` covers all) → `Command` (`PutState` / `Operation` / `Rest`, path relative to `/smarthome`) → client `request`; the new state returns as an event.
4. `PollItem::Subscribed` after the first subscribe or a resubscribe = events may be lost → consumers re-read all state.

## Invariants
- API facts (enum values, writable fields, state `@type`s, operations, endpoints) come only from `schema/schema.json`; no duplicated hand tables.
- Tolerant reading: unknown enum values, fields, services and `@type`s never fail decoding. Strict writing: only fields the schema allows.
- One mapping: all HA entity logic lives in `bshb-ha`; bridge and integration only translate it.
- Generated code is never edited by hand: change `xtask/src/codegen/`, run `cargo xtask codegen`; `codegen --check` (also a unit test in xtask) fails when stale.
- Pure crates (`bshb-model`, `bshb-ha`) do no I/O.
- No `unwrap`/`expect`/`panic!` outside tests; `thiserror` errors; clippy pedantic.
- `bshb-ha` public enums (`Platform`, `HaValue`, `HaCommand`, `Method`) are matched exhaustively in `bshb-mqtt` and `bshb-py`: a new variant updates those consumers in the same step.

## Tolerant decoding (bshb-model)
Decoding goes through `serde_json::Value` (`src/wire.rs`, `Reader`/`Writer`):
- `null` = absent; state fields are `Option`.
- A value that does not fit its field type stays in the model's `extra` map; unread fields land there too; `extra` is written back on serialization (round trip keeps everything).
- Integers accept integral floats (`17.0`).
- Lists decode element by element: missing/`null`/non-list → empty `Vec` (a non-list stays in `extra`); misfit elements are skipped and the original list is kept in `extra` and wins on serialization.
- String enums (`string_enum!`): case-insensitive parse, `Unknown(String)` fallback, serialize the canonical wire value; `KNOWN`, `WIRE_VALUES`, `as_str`, `is_unknown`.
- Only identifying fields are required (`id`; `ServiceData` also `deviceId`); without them the core model fails, and an `Event` falls back to `Unknown`.

## Discrimination
- `ServiceState`: one variant per schema service, chosen by `@type`; unknown `@type` / non-object → `Unknown { state_type, raw }`. `ServiceData` uses `from_value_for_service(id, state)`: a state without `@type`, or of a service whose schema has no `stateType`, decodes as that service's state.
- `Event`: `DeviceServiceData`, `device`, `room`, `message`, `scenario` → core models; any other schema `@type` → `Other(TypedObject)`; else `Unknown { type_name, raw }`. `Event::from_value` never fails.

## Patches (writing)
A generated state doubles as a `PUT` patch: `None` fields are skipped, `@type` is written. Build with `with_<field>` methods or struct update syntax. `meta::Tagged` adds the `@type` to a `TypeModel` used as a top-level request body. Runtime metadata: `StateModel::META`, `ServiceState::meta()`, `service_meta(id)`, `SERVICES`; `Access::may_write()` (`Read` forbids, `ReadWrite`/`Unspecified` allow).

Codegen naming, enum sharing and typed nested objects: [references/codegen.md](references/codegen.md).

## Code
`crates/bshb-model/src/{wire,event,service_data,meta}.rs`, `xtask/src/codegen/{emit,naming,schema}.rs`; fixture round-trip tests in `crates/bshb-model/tests/` (sanitized data in `tests/data/`).
