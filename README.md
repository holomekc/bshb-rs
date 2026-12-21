# bshb-rs

Rust client for the Bosch Smart Home Controller, a Home Assistant MQTT bridge and a native
Home Assistant integration.

| Crate / folder | Purpose |
|---|---|
| `bosch-smart-home-bridge` | API library (pairing, client cert, long polling, typed models) |
| `bshb-model` | Typed models of the API, generated from the schema |
| `bshb-ha` | Home Assistant entities, values and commands of an installation |
| `bshb-hub` | Live view of a controller for Home Assistant (state, event feed, reconnects) |
| `bshb-py` | Python package `bshb` (PyO3) on top of `bshb-hub` |
| `bshb-mqtt` | Bridge with Home Assistant MQTT discovery |
| `custom_components/bshb` | Home Assistant integration (domain `bshb`), local push |

Status: early, not usable yet.

## bshb-mqtt

Mirrors devices, rooms, scenarios, user-defined states and controller features (messages, open
windows, automation rules, software update, …) to MQTT and announces them to Home Assistant via
MQTT discovery, including device triggers for key presses.

```sh
# once: create the client certificate and pair it (press the controller button when asked)
bshb-mqtt -c bshb-mqtt.toml pair
# run
bshb-mqtt -c bshb-mqtt.toml
```

Configuration: [`bshb-mqtt.example.toml`](crates/bshb-mqtt/bshb-mqtt.example.toml). Every key can
also be set as option or environment variable (`bshb-mqtt --help`), e.g. `BSHB_SHC_HOST`,
`BSHB_SHC_SYSTEM_PASSWORD`, `BSHB_MQTT_URL=mqtt://user:password@broker:1883`.

Docker (static binary, certificate and key in `/data`):

```sh
docker build -f crates/bshb-mqtt/Dockerfile -t bshb-mqtt .
docker run -d --name bshb-mqtt -v "$PWD/data:/data" --user "$(id -u):$(id -g)" \
  -e BSHB_SHC_HOST=shc.local -e BSHB_SHC_SYSTEM_PASSWORD=... \
  -e BSHB_MQTT_URL=mqtt://broker:1883 bshb-mqtt
```

Topics (base `bshb`):

| Topic | Content |
|---|---|
| `bshb/bridge/state` | `online` / `offline` (retained, last will) |
| `bshb/bridge/info` | version, controller version, counts |
| `bshb/<device>/availability` | `online` / `offline` |
| `bshb/<device>/<entity>` | state: `ON`/`OFF`, number, text, JSON for climate, cover, light and update; `None` = unknown |
| `bshb/<device>/<entity>/attributes` | extra state attributes (JSON) |
| `bshb/<device>/<entity>[/<attribute>]/set` | commands |
| `bshb/<device>/<climate>/temporary/set` | temporary temperature, see below |
| `homeassistant/<component>/bshb/<entity>/config` | discovery (`device_automation` for device triggers) |

Temporary temperature of a room (back to the schedule afterwards): publish
`{"temperature": 21.5, "duration": 90}` (minutes) or
`{"temperature": 21.5, "until": "2026-12-21T18:00:00+01:00"}` (RFC 3339 with offset) to the
room's `temporary/set` topic. The bridge sends the end in local time; in Docker set the time
zone with `-e TZ=Europe/Berlin`.

## Home Assistant integration

Copy `custom_components/bshb` into the Home Assistant configuration (or add the repository to
HACS) and add *Bosch Smart Home (local)*. It runs alongside Home Assistant's own Bosch SHC
integration. Setup asks for the controller's address, then either pairs a new client
certificate (system password + button on the controller) or takes an existing certificate and
key in PEM format.

Development:

```sh
uv venv .venv-ha --python 3.14
uv pip install -r requirements_test.txt maturin
(cd crates/bshb-py && maturin develop)
pytest
cargo xtask translations   # after changing strings.json or crates/bshb-ha/translations
```
