# 001 – MQTT bridge + native HA integration, live test

Goal: SHC devices usable in Home Assistant both via `bshb-mqtt` (MQTT discovery) and via the native integration `bshb`, verified against a real controller.

## Acceptance criteria
- [x] `bshb-mqtt` runs against a real SHC + broker: discovery creates devices/entities in HA, states update via long polling, a command (switch/climate) reaches the SHC, removal on shutdown/offline works.
- [x] `custom_components/bshb` + wheel `bshb` (aarch64 musl, abi3) load in HA 2026.12 / Python 3.14; config flow with an existing client certificate works; entities show live values; a command works.
- [x] Full check green (cargo fmt/clippy/test/deny, codegen check, ruff/mypy/pytest).
- [ ] No private data, no provenance hints in tree or history of `main`.
- [x] Spec skills exist (`bshb-architecture`, `bshb-client`, `bshb-ha-mapping`, `bshb-ops`) and are attached to the area agents.

## Steps
1. [x] mqtt: bridge crate merged (ea10a6b); live: 22 devices, 130 entities, switch round trip, LWT → unavailable; retained topics cleared afterwards.
2. [x] hass: bshb-py + custom_components (running, worktree `feat/ha-integration`, started before flow).
3. [x] control room: merge both, full check, code review.
4. [x] control room: live test bridge (local run against controller + broker), then integration (wheel + custom component in HA); pause the existing Bosch integration only if needed.
5. [x] flow:cleanup: spec skills from the finished code.

## Decisions
- Steps 1–2 keep their worktrees/branches (started before switching to flow); new steps follow flow (main checkout, no agent commits).
- Live tests use the client certificate the existing HA Bosch integration already paired (no button press needed).
- HA domain `bshb`, coexists with core `bosch_shc`.
- Python package via PyO3 wheels; PyPI later.

## Result
- Native integration live: config flow with existing certificate, 22 devices / 129 entities, switch round trip.
- History: main tree clean; orphaned commits on the remote remain until the repo is recreated before going public.
