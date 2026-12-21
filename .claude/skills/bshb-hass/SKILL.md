---
name: bshb-hass
description: Native Home Assistant integration - bshb-hub (live controller view), the PyO3 wheel bshb-py and custom_components/bshb (config flow, reauth/reconfigure, repairs, diagnostics, translations). Read when working on any of them.
---

# Native HA integration (`bshb-hub` → `bshb-py` → `custom_components/bshb`)

Entity logic stays in `bshb-ha` (skill `bshb-ha-mapping`); these layers only cache, transport and translate it.

## bshb-hub (`crates/bshb-hub`)
The one controller runtime, also under `bshb-mqtt`.
- `Controller` trait (`get`, `send`, `feed` → `EventFeed` of `FeedItem::{Subscribed, Event, Error}`); `ShcController` wraps the client. `ControllerError` = `Unreachable | Tls | NotPaired | Http{status,code} | Config | Protocol` (401/403 and TLS alerts → `NotPaired`; from a system source that only means "feature absent", the main documents prove the pairing).
- `Installation` (`src/installation.rs`): cached documents (devices, services, rooms, scenarios, user-defined states, system sources incl. `/information`, read once and mirrored as `Documents.information`) → `Snapshot { controller, devices, entities }` (always includes the controller restart button; devices parents first, a parent missing from the snapshot → under the controller; entities carry `object_id`), `value`, `attributes`, `repair_issues`, `device_triggers`, `is_available`, `apply(event)` / `replace(documents)` → `Applied { changed, structure_changed }`, anonymized `diagnostics` (device ids → `device_<n>`). System events: changed paths come from diffing documents (clone only for non-device `@type`s). Time-dependent values (motion hold): `ServiceStates::set_now(clock::now_millis())`; `expires_at` per entity (recomputed for `Applied.changed`, all on structure change), `next_expiry`, `expire()`.
- `Hub` (`src/hub.rs`, cheap `Clone`): `connect(controller, HubConfig { probe_interval = 30 s, system_refresh_interval = 300 s })`, `start()` once → `Update { changed, structure_changed, refreshed, online, error }` (`merge` keeps the latest status), `snapshot`, `value`, `attributes`, `repair_issues`, `fix_issue` (deletes the message), `device_triggers`, `command`, `diagnostics`, `stop`, `close`. Non-live system sources are re-read every `system_refresh_interval` and right after `command` wrote one (request path at or below the source path; `Notify` wakes the run loop). While online the run loop also sleeps until `next_expiry` and applies `expire()`.
- `clock::now_millis` = system clock shifted by Tokio's paused-time offset: `#[tokio::test(start_paused = true)]` + `tokio::time::advance` test timed behaviour without an injectable clock.
- `tokio::select!`: never await inside an arm (keeps e.g. a `watch::Ref` alive → future not `Send`); return an enum and await afterwards.
- `Subscribed` → reload all documents, `Update { refreshed, changed = all }`. Error → offline update; while offline a probe every `probe_interval` refreshes. Structure change (devices/scenarios/user states added, removed, renamed, moved; service set changed) → `structure_changed`: the snapshot is outdated.
- `command(unique_id, HaCommand)` → `bshb_ha` (`SystemStates::command`) → each request sent to `/smarthome{path}` in order; the new state comes back through the feed.
- Feature `testing`: `FakeController` (documents in memory, pairing with button presses, reachability, `push_event`/`push_error`/`resubscribe`, recorded `requests`; PUT/POST state changes are merged and pushed back as events).

## bshb-py (`crates/bshb-py`, Python package `bshb`)
- PyO3 `abi3-py313` cdylib `bshb._core`, maturin, `python-source = "python"`. One tokio runtime (2 workers) via `pyo3-async-runtimes`; `log`/`tracing` records go to Python logging (`pyo3-log`).
- API (`python/bshb/_core.pyi`, usage in `crates/bshb-py/README.md`): `Certificate`, `generate_certificate`, `public_information`, `pair`, `Hub.connect(...)` (`snapshot`, `value`, `available`, `attributes`, `repair_issues`, `fix_issue`, `device_triggers`, `command`, `updates()`, `diagnostics`, `close`, `online`, `last_error`, `not_paired`), `Update`; TypedDicts in `types.py`; `bshb.testing.FakeController`.
- Errors (`_errors.py`, raised from Rust): `BshbError` > `CannotConnect`, `TlsError`, `NotPaired`, `PairingError`, `ControllerError`, `CommandError`, `InvalidCertificate`, `UsageError`.

## custom_components/bshb (domain `bshb`, hub, `local_push`)
- Coexists with core `bosch_shc`. 12 platforms (11 + `update`), one generic `BshbEntity` (`entity.py`, extra state attributes from `hub.attributes`); each platform file adds `runtime_data.entities("<platform>")`.
- Extras: `device_trigger.py` (library triggers, fired from the event entity's state), entity service `bshb.set_temporary_temperature` (`services.yaml`), zeroconf (`_http._tcp`, name `bosch shc*`) into the config flow, message repairs (fixable, `repairs.py`).
- Climate: defines `native_*` temperature properties plus the old names forwarding to them (test env HA 2026.10 lacks `native_*`, live 2026.12 warns without them) until the minimum HA is 2026.12.
- Ids (stable): entry `unique_id` = `format_mac(macAddress)`; entity unique id `<entry unique id>_<bshb-ha unique id>`; device identifier `(bshb, "<entry unique id>_<device id>")`, `via_device` from the snapshot (registered in snapshot order, parents first; unknown → controller); devices missing from the snapshot are removed.
- Entity ids: `self.entity_id = "<platform>.<object_id>"` → HA uses it as suggested object id (no device-name prefix); a pre-registered unique id keeps its entity id.
- Setup removes registry entries whose unique id the snapshot now has on another platform (core HA has no stale-entity cleanup); entities merely missing stay (a source failing at setup must not cost registry settings). The MQTT bridge clears the old discovery topic instead.
- Push model (`hub.py` `BshbHub`): listeners per unique id; `structure_changed` → entry reload; online change → all entities; other errors or a stream end → reload after 60 s. `available` = hub online and device available.
- Config flow, reauth, reconfigure, options, repairs, diagnostics: [references/flows.md](references/flows.md).

## Translations
`strings.json` is hand-written (config, options, exceptions, services, issues). `translations/en.json` = `strings.json` + `entity` + `issues` (merged; duplicate key = error) from `crates/bshb-ha/translations/en.json`; `de.json` = its own German texts + `entity` from bshb-ha `de.json`. Regenerate with `cargo xtask translations` after changing `strings.json` or bshb-ha translations; `--check` (and the xtask test `translations_are_up_to_date`) fails when stale. `tests/test_translations.py` checks key parity en/de, placeholders, and that every translation key / error used in code exists.

## Tests
- Rust: `crates/bshb-hub/tests/hub.rs` (fake controller).
- Python library: `crates/bshb-py/tests/` (needs `maturin develop`).
- Pitfalls (HA 2026.10 test env): a device has one config entry, use `config_entry_id` / `async_get_device_by_identifier(identifier, entry_id)` (`DeviceEntry.config_entries`, `async_get_device` raise); `async_progress_by_handler` hides a flow until its first step returns (reauth doing I/O → `async_block_till_done()` first); the hub coalesces back-to-back events, so await each `push_event` (e.g. on the `event_type` attribute).
- Integration: `tests/` with `pytest-homeassistant-custom-component` (pinned in `requirements_test.txt`) against `bshb.testing.FakeController` on the sanitized `bshb-ha` installation fixture. Setup commands: `README.md` (Development); wheel and live test: skill `bshb-ops`.
