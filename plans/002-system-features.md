# 002 – System features beyond device services

Goal: expose controller-level features in HA (both MQTT and native): open windows, security gaps, alarm details, system states, firmware update, messages, heating extras, automations/presence, energy history, discovery and device triggers.

## Acceptance criteria
- [ ] Open doors/windows/others: count sensors with lists as attributes + "any open" binary sensor (`/doors-windows/openwindows`).
- [ ] Security gaps: sensor (count, list with device + type) + problem binary sensor; updated by long polling (`securityGapState`).
- [ ] Alarm panel: profile names from `/intrusion/profiles`, arming delay as pending with remaining time, incidents as event entity.
- [ ] Smoke system and water alarm system: state entities + mute buttons.
- [ ] Controller: `update` entity (updateState, install via `startSoftwareUpdate`), restart button (config, disabled by default).
- [ ] Messages: count sensor + event entity; native: each message is a HA repair issue (translated by message code, placeholders from arguments), fixing/ignoring deletes it on the controller.
- [ ] Heating: next setpoint + next change sensors, schedule select per room (`/schedule/meta`), away mode switch, temporary temperature with duration (native: entity service; MQTT: JSON command topic).
- [ ] Automations (`/automation/rules`): enable switch + trigger button per rule; presence simulation switch; motion lights switch; heat surplus, air purity guardian, boiler relay, temperature drop service where present (tolerant when absent: 404/503 = feature missing).
- [ ] Device triggers for keypads/universal switches (native `device_trigger`, MQTT `device_automation` discovery).
- [ ] Native only: zeroconf discovery in the config flow; energy history of power meters imported as long-term statistics.
- [ ] Full check green; live check at the reference installation for everything it has (no writes that change alarm, firmware, reboot or heating there).

## Steps
1. [x] ha: system layer in `bshb-ha` (sources list, `SystemStates` incl. long-poll `@type` updates, entities/values/commands/translations for all criteria above; device-trigger and energy-statistics helpers).
2. [x] control room: merge native integration branch (plan 001), then contracts for steps 3–4.
3. [x] hass: extend `bshb-hub` with the system layer (fetch `system_sources()`, apply poll `@type` events, expose system entities/values/commands) so there is one runtime.
3b. [x] mqtt: move the bridge onto `bshb-hub` (drop its own cache/refresh engine), then new platforms `update`, `device_automation`, temporary-temperature topic.
4. [ ] hass: wire system layer (fix climate deprecations: native_* temperature attributes; bshb-py API, repairs, entity service, zeroconf, device triggers, statistics import).
5. [ ] control room: full check, review, live check, flow:cleanup.

## Decisions
- One mapping: `bshb-ha` declares which REST paths it needs (`system_sources()`); bridge and integration fetch them generically via the client and feed the results back. No client crate changes unless a call is missing.
- Feature detection by response: 404/403/503 or empty → no entities.
- Open windows house-wide only (room is in the attributes); no per-room entities.
- Messages map to repairs only in the native integration; MQTT gets the count sensor + event.
- Temporary temperature in both: native entity service `bshb.set_temporary_temperature`; MQTT via a JSON command topic `…/temporary/set` `{"temperature":…,"duration":…}` (+ schedule select, away switch).
- One runtime: `bshb-hub` is the only controller runtime (snapshot, system sources, long poll, commands); bridge and Python binding both sit on it.
- No geofencing: the reference controller does not offer it; no code for features we cannot run.
- Energy backfill only native (recorder statistics); MQTT cannot import history.
- Live checks are read-only for alarm, firmware, reboot, heating schedules; a harmless config switch may be toggled and restored.
- [x] Live follow-ups: counts render as `0`, message/incident timestamps RFC 3339.
- [ ] Open: MQTT entity ids of the temperature-drop switches come out as `switch.<room>_<room>_temperaturabsenkung…` although name (`Temperaturabsenkung bei offenem Fenster`) and device (`<room>`) are right — find why HA doubles the room.
