# 007 Next change = next switch point of the active schedule

Goal: the room sensor `next_change` is never unknown while a schedule is active: it shows the
controller's `nextSetPointTemperatureChange`, else the next switch point of the active schedule
(also when the temperature stays the same, e.g. a flat schedule → tomorrow 00:00).

## Acceptance criteria
- [x] `next_change` = `nextSetPointTemperatureChange` when the controller sends it.
- [x] Otherwise the next switch point after "now" of the device's active schedule
      (`GET /schedule/<deviceId>`: `profiles[].day` MONDAY…SUNDAY,
      `switchPoints[].startTimeMinutes` local minutes of the day), as RFC 3339 UTC, local time
      in the controller time zone (`GET /configuration/timezone` → `{"timeZoneId": "Europe/Berlin"}`;
      missing → UTC). DST-correct. A switch point exactly at "now" counts as passed.
- [x] No schedule document, no switch points or no clock → unknown (as before).
- [x] The hub reads the device schedules at start/resubscribe, re-reads them periodically and
      after a `RoomClimateControl` event of that device, sets the clock on every periodic
      refresh and re-publishes values that changed because time passed (≤ refresh interval
      stale).
- [x] MQTT bridge and HA integration get it through the hub (no own logic).

## Contract (set by the control room)
`bshb-ha` (public, re-exported from the crate root):
- `pub fn device_sources(devices: &[Value]) -> Vec<String>`: `/schedule/<deviceId>` for every
  device with the `RoomClimateControl` service (ids path-encoded like other paths). Inserted with
  `SystemStates::insert_source` like the static sources, same status rules; not live.
- `pub fn device_source_after(event: &Value) -> Option<String>`: the path to re-read after a
  long-poll result (`DeviceServiceData` of `RoomClimateControl` → `/schedule/<deviceId>`).
- `SystemStates::set_now(&mut self, unix_millis: i64) -> bool`: the wall clock used for
  time-dependent values; returns whether a value may have changed (clock changed).
- `/configuration/timezone` becomes an ordinary static, non-live entry of `system_sources()`.
- Room entities read the schedule through `merge_into` like `/schedule/meta`.

## Steps
1. ha: contract + computation (TDD; jiff with bundled tzdb only, no system tz, pure).
2. hub: read/refresh device sources, timezone, clock via `clock.rs`, re-evaluate on refresh.
3. Control room: snapshot updates, full check, live check on cho.

## Decisions
- Next switch point instead of a text: the sensor stays a timestamp (user's choice).
- Clock injected (`set_now`) to keep `bshb-ha` pure and testable.
