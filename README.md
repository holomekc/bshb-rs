# bshb-rs

Rust client for the Bosch Smart Home Controller and a Home Assistant MQTT bridge.

| Crate | Purpose |
|---|---|
| `bosch-smart-home-bridge` | API library (pairing, client cert, long polling, typed models) |
| `bshb-mqtt` | Bridge with Home Assistant MQTT discovery |

Status: early, not usable yet.

## bshb-mqtt

Mirrors devices, rooms, scenarios and user-defined states to MQTT and announces them to Home
Assistant via MQTT discovery.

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
| `bshb/<device>/<entity>` | state: `ON`/`OFF`, number, text, JSON for climate, cover and light; `None` = unknown |
| `bshb/<device>/<entity>[/<attribute>]/set` | commands |
| `homeassistant/<component>/bshb/<entity>/config` | discovery |
