# 004 – Gaps before replacing the existing integration in the reference home

Goal: everything the reference home uses from the existing integration is available in bshb (native and MQTT), so the switch-over loses nothing that automations, dashboards or HomeKit rely on.

## Acceptance criteria
- [x] Motion detectors: a `binary_sensor` (device class motion) that turns on with each new `LatestMotion` event and off after a fixed hold time (no controller state for "motion now"); restart/refresh does not fake a motion.
- [x] Twinguard and smoke detectors: a `binary_sensor` (device class smoke) from the device's alarm state (on while smoke alarm / primary alarm is active), plus a `button` to start the smoke test where the schema allows it. (no smoke-test button: SmokeDetectorCheck has only read-only fields)
- [x] Presence simulation: writable `switch` instead of a read-only `binary_sensor` (same unique id is fine if the platform changes; old entity must not linger).
- [x] After a command to a non-live system source (temperature drop, heat surplus) the new state shows within seconds, not after the 300 s refresh.

## Steps
1. [x] ha: criteria 1–3 in bshb-ha (+ translations, coverage, mqtt snapshot regenerated).
2. [x] hass: criterion 4 in bshb-hub (refresh after command).
3. [x] check + review + commit; wheel to the reference home.

## Decisions
- Motion hold time: 3 minutes, a constant (matches common motion sensors; HomeKit needs an on/off motion state).
- Valve entities, the EMMA meter and the installation-profile select are not needed for the switch-over: left out.
