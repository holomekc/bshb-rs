---
name: bshb-hass
description: Native Home Assistant integration - bshb-hub (live controller view), the PyO3 wheel bshb-py and custom_components/bshb (config flow, reauth/reconfigure, repairs, diagnostics, translations). Read when working on any of them.
---

# Native HA integration (`bshb-hub` → `bshb-py` → `custom_components/bshb`)

Entity logic stays in `bshb-ha` (skill `bshb-ha-mapping`); these layers only cache, transport and translate it.

## bshb-hub (`crates/bshb-hub`)
- `Controller` trait (`get`, `send`, `feed` → `EventFeed` of `FeedItem::{Subscribed, Event, Error}`); `ShcController` wraps the client. `ControllerError` = `Unreachable | Tls | NotPaired | Http{status,code} | Config | Protocol` (401/403 and TLS alerts → `NotPaired`).
- `Installation` (`src/installation.rs`): cached documents (`/information`, devices, services, rooms, scenarios, user-defined states) → `Snapshot { controller, devices, entities }`, `value`, `is_available`, `apply(event)` / `replace(documents)` → `Applied { changed, structure_changed }`, anonymized `diagnostics` (device ids → `device_<n>`).
- `Hub` (`src/hub.rs`, cheap `Clone`): `connect(controller, HubConfig { probe_interval = 30 s })`, `start()` once → `Update { changed, structure_changed, refreshed, online, error }` (`merge` keeps the latest status), `snapshot`, `value`, `command`, `diagnostics`, `close`.
- `Subscribed` → reload all documents, `Update { refreshed, changed = all }`. Error → offline update; while offline a probe every `probe_interval` refreshes. Structure change (devices/scenarios/user states added, removed, renamed, moved; service set changed) → `structure_changed`: the snapshot is outdated.
- `command(unique_id, HaCommand)` → `bshb_ha::command` → each request sent to `/smarthome{path}` in order; the new state comes back through the feed.
- Feature `testing`: `FakeController` (documents in memory, pairing with button presses, reachability, `push_event`/`push_error`/`resubscribe`, recorded `requests`; PUT/POST state changes are merged and pushed back as events).

## bshb-py (`crates/bshb-py`, Python package `bshb`)
- PyO3 `abi3-py313` cdylib `bshb._core`, maturin, `python-source = "python"`. One tokio runtime (2 workers) via `pyo3-async-runtimes`; `log`/`tracing` records go to Python logging (`pyo3-log`).
- API (`python/bshb/_core.pyi`, usage in `crates/bshb-py/README.md`): `Certificate`, `generate_certificate`, `public_information`, `pair`, `Hub.connect(...)` (`snapshot`, `value`, `available`, `command`, `updates()`, `diagnostics`, `close`, `online`, `last_error`, `not_paired`), `Update`; TypedDicts in `types.py`; `bshb.testing.FakeController`.
- Errors (`_errors.py`, raised from Rust): `BshbError` > `CannotConnect`, `TlsError`, `NotPaired`, `PairingError`, `ControllerError`, `CommandError`, `InvalidCertificate`, `UsageError`.

## custom_components/bshb (domain `bshb`, hub, `local_push`)
- Coexists with core `bosch_shc`. 11 platforms, one generic `BshbEntity` (`entity.py`); each platform file adds `runtime_data.entities("<platform>")`.
- Ids (stable): entry `unique_id` = `format_mac(macAddress)`; entity unique id `<entry unique id>_<bshb-ha unique id>`; device identifier `(bshb, "<entry unique id>_<device id>")`, devices `via_device` the controller; devices missing from the snapshot are removed.
- Push model (`hub.py` `BshbHub`): listeners per unique id; `structure_changed` → entry reload; online change → all entities; other errors or a stream end → reload after 60 s. `available` = hub online and device available.
- Config flow, reauth, reconfigure, options, repairs, diagnostics: [references/flows.md](references/flows.md).

## Translations
`strings.json` is hand-written (config, options, exceptions, issues). `translations/en.json` = `strings.json` + `entity` from `crates/bshb-ha/translations/en.json`; `de.json` = its own German texts + `entity` from bshb-ha `de.json`. Regenerate with `cargo xtask translations` after changing `strings.json` or bshb-ha translations; `--check` (and the xtask test `translations_are_up_to_date`) fails when stale. `tests/test_translations.py` checks key parity en/de, placeholders, and that every translation key / error used in code exists.

## Tests
- Rust: `crates/bshb-hub/tests/hub.rs` (fake controller).
- Python library: `crates/bshb-py/tests/` (needs `maturin develop`).
- Integration: `tests/` with `pytest-homeassistant-custom-component` (pinned in `requirements_test.txt`) against `bshb.testing.FakeController` on the sanitized `bshb-ha` installation fixture. Setup commands: `README.md` (Development); wheel and live test: skill `bshb-ops`.
