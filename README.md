<p align="center">
  <img src="custom_components/bshb/brand/icon@2x.png" width="128" alt="Bosch Smart Home (local)">
</p>

<h1 align="center">bshb-rs</h1>

<p align="center">
  The Bosch Smart Home Controller, local and in Rust:<br>
  a client library, an MQTT bridge and a native Home Assistant integration.
</p>

<p align="center">
  <a href="https://github.com/holomekc/bshb-rs/actions/workflows/ci.yml"><img src="https://github.com/holomekc/bshb-rs/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/holomekc/bshb-rs/releases"><img src="https://img.shields.io/github/v/release/holomekc/bshb-rs" alt="Release"></a>
  <a href="https://pypi.org/project/bshb/"><img src="https://img.shields.io/pypi/v/bshb" alt="PyPI"></a>
  <a href="https://crates.io/crates/bosch-smart-home-bridge"><img src="https://img.shields.io/crates/v/bosch-smart-home-bridge" alt="crates.io"></a>
  <img src="https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fraw.githubusercontent.com%2Fholomekc%2Fbshb-rs%2Fmain%2Fhacs.json&query=%24.homeassistant&label=Home%20Assistant&logo=homeassistant&logoColor=white&color=41BDF5" alt="Home Assistant">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/holomekc/bshb-rs" alt="License: MIT"></a>
</p>

---

## What it is

| Part | What you get |
|---|---|
| **Home Assistant integration** | `custom_components/bshb`, *Bosch Smart Home (local)*: talks to the controller directly, no MQTT broker needed. |
| **MQTT bridge** | `bshb-mqtt`: mirrors the controller to MQTT with Home Assistant discovery. A static binary or a small Docker image. |
| **Rust library** | `bosch-smart-home-bridge`: pairing, client certificates, REST and long polling, with typed models. |

All three share one mapping of controller services to Home Assistant entities, so the
integration and the bridge show the same entities with the same ids.

## Features

- **Local push**: events arrive by long polling, nothing goes through a cloud.
- **Devices**: room climate (HVAC modes, boost, temporary temperature), thermostat settings,
  shutters, blinds and awnings, lights (brightness, color temperature, color), plugs and
  switches with power and energy, door and window contacts, motion, smoke detectors and
  Twinguard air quality, water leakage, cameras, intrusion alarm with its profiles.
- **Buttons and keypads** as event entities and device triggers (short and long press).
- **Scenarios** as buttons, **user-defined states** as switches.
- **Controller features**: firmware update entity, open doors and windows, messages,
  automation rules (enable and trigger), heating schedules, away mode, temperature drop.
- **Translated names** (English, German, French, Dutch, Italian, Spanish, Portuguese, Polish, Czech, Slovak, Danish, Swedish, Norwegian, Finnish) and **English entity ids** in every language.
- **Robust against new devices and firmware**: unknown devices, services and values are
  skipped, never fatal; commands only write fields the controller allows to be written.

## Home Assistant integration

**Install** with [HACS](https://hacs.xyz): *HACS → ⋮ → Custom repositories*, add
`https://github.com/holomekc/bshb-rs` as type *Integration*, install **Bosch Smart Home
(local)** and restart Home Assistant.

**Configure**: *Settings → Devices & services → Add integration → Bosch Smart Home (local)*;
controllers on the network are also discovered. Enter the controller's address, then either

- **pair** a new client: enter the system password and press the button on the controller, or
- use an **existing certificate** and key (PEM).

The integration finds the Bosch devices and creates their entities. The controller pushes
changes through long polling. Names follow Home Assistant's language; entity ids are English
in every language. Use *Reconfigure* on the entry after a new address.

| | |
|---|---|
| Platforms | alarm control panel, binary sensor, button, climate, cover, event, light, number, select, sensor, switch, update |
| Service | `bshb.set_temporary_temperature`: a room's temperature for a `duration` or `until` a time, then back to the schedule |
| Device triggers | key presses of buttons and universal switches |
| Repairs | controller messages appear as repair issues; fixing one deletes the message |
| Options | certificate verification |
| Also | reauthentication, diagnostics (anonymized) |

## MQTT bridge

Images for `linux/amd64` and `linux/arm64` are published as `ghcr.io/holomekc/bshb-mqtt`;
every release also carries static binaries (`bshb-mqtt-linux-amd64`, `bshb-mqtt-linux-arm64`).

**1. Pair once**: creates the client certificate and key in `./data` (press the button on the
controller when asked).

```sh
docker run --rm -it -v "$PWD/data:/data" --user "$(id -u):$(id -g)" \
  -e BSHB_SHC_HOST=shc.example -e BSHB_SHC_SYSTEM_PASSWORD \
  ghcr.io/holomekc/bshb-mqtt pair
```

**2. Run**: Home Assistant picks the devices up through MQTT discovery.

```yaml
services:
  bshb-mqtt:
    image: ghcr.io/holomekc/bshb-mqtt:latest
    restart: unless-stopped
    user: "1000:1000" # owner of ./data
    volumes:
      - ./data:/data
    environment:
      BSHB_SHC_HOST: shc.example
      BSHB_MQTT_URL: mqtt://user:password@mosquitto:1883
      TZ: Europe/Berlin
```

Without Docker: `bshb-mqtt -c bshb-mqtt.toml pair`, then `bshb-mqtt -c bshb-mqtt.toml`.

<details>
<summary><b>Configuration</b></summary>

Every key can be set in a TOML file ([example](crates/bshb-mqtt/bshb-mqtt.example.toml), `-c`
or `BSHB_CONFIG`), as environment variable or as command line option (`bshb-mqtt --help`).
Command line wins over environment, environment over the file.

| Key | Environment | Default | Meaning |
|---|---|---|---|
| `log_level` | `BSHB_LOG_LEVEL` | `info` | log filter (`RUST_LOG` wins) |
| `shc.host` | `BSHB_SHC_HOST` | required | controller host name or address |
| `shc.cert_file` / `shc.key_file` | `BSHB_SHC_CERT_FILE` / `BSHB_SHC_KEY_FILE` | `bshb-client-cert.pem` / `bshb-client-key.pem` | client certificate and key (PEM), relative to the working directory (`/data` in Docker) |
| `shc.system_password` | `BSHB_SHC_SYSTEM_PASSWORD` | | only for `pair` |
| `shc.tls` | `BSHB_SHC_TLS` | `bosch-root-ca` | controller certificate check, or `insecure` |
| `shc.client_name` | `BSHB_SHC_CLIENT_NAME` | `bshb-mqtt` | name in the controller's client list |
| `mqtt.url` | `BSHB_MQTT_URL` | | `mqtt[s]://[user[:password]@]host[:port]` |
| `mqtt.host`, `port`, `username`, `password`, `tls` | `BSHB_MQTT_HOST`, … | | explicit settings, override the URL |
| `mqtt.ca_file` | `BSHB_MQTT_CA_FILE` | public root CAs | broker CA certificates (PEM) |
| `mqtt.client_id` | `BSHB_MQTT_CLIENT_ID` | `bshb-mqtt` | MQTT client id |
| `mqtt.base_topic` | `BSHB_BASE_TOPIC` | `bshb` | root of all bridge topics |
| `mqtt.bridge_info` | `BSHB_BRIDGE_INFO` | `true` | publish `<base>/bridge/info` |
| `homeassistant.discovery` | `BSHB_DISCOVERY` | `true` | publish discovery configs |
| `homeassistant.discovery_prefix` | `BSHB_DISCOVERY_PREFIX` | `homeassistant` | discovery prefix |
| `homeassistant.language` | `BSHB_LANGUAGE` | `en` | entity names: `en`, `de`, `fr`, `nl`, `it`, `es`, `pt`, `pl`, `cs`, `sk`, `da`, `sv`, `nb`, `fi` |

</details>

<details>
<summary><b>Topics</b></summary>

| Topic | Content |
|---|---|
| `bshb/bridge/state` | `online` / `offline` (retained, last will) |
| `bshb/bridge/info` | version, controller version, counts |
| `bshb/<device>/availability` | `online` / `offline` |
| `bshb/<device>/<entity>` | state: `ON`/`OFF`, number, text, JSON for climate, cover, light and update; `None` = unknown |
| `bshb/<device>/<entity>/attributes` | extra state attributes (JSON) |
| `bshb/<device>/<entity>[/<attribute>]/set` | commands (retained commands are ignored) |
| `homeassistant/<component>/bshb/<entity>/config` | discovery (`device_automation` for device triggers) |

**Temporary temperature** of a room, back to the schedule afterwards: publish
`{"temperature": 21.5, "duration": 90}` (minutes) or
`{"temperature": 21.5, "until": "2026-12-21T18:00:00+01:00"}` to
`bshb/<device>/<climate>/temporary/set`. The bridge sends the end in local time, so set `TZ`
in Docker.

</details>

## Rust library

[`bosch-smart-home-bridge`](https://crates.io/crates/bosch-smart-home-bridge) (client) and
[`bshb-model`](https://crates.io/crates/bshb-model) (typed models) on crates.io:

```sh
cargo add bosch-smart-home-bridge bshb-model
```

```rust
use bosch_smart_home_bridge::{
    BshcClient, ClientCertificate, Pairing, PollItem, ServerVerification, generate_identifier,
};
use futures_util::StreamExt as _;

// Once: create a client certificate and pair it (press the button on the controller).
let certificate = ClientCertificate::generate()?;
let client = BshcClient::builder("shc.example")
    .client_certificate(certificate.clone())
    .server_verification(ServerVerification::BoschRootCa)
    .build()?;
client.pair(&Pairing::new("my-app", generate_identifier(), system_password)).await?;
// Keep certificate.certificate_pem() and certificate.private_key_pem();
// next time: ClientCertificate::from_pem_files("cert.pem", "key.pem")?

// Reads deserialize into the typed models or any serde type.
let devices: Vec<bshb_model::Device> = client.devices().await?;

// Events by long polling; resubscribes and backs off on its own.
let mut events = client.events();
while let Some(item) = events.next().await {
    if let PollItem::Event(event) = item {
        println!("{event}");
    }
}
```

More in [`examples/`](crates/bosch-smart-home-bridge/examples) (`pair`, `read`).

## Development

<details>
<summary><b>Repository layout</b></summary>

| Crate / folder | Purpose |
|---|---|
| `crates/bosch-smart-home-bridge` | client library: pairing, certificates, TLS, REST, long polling |
| `crates/bshb-model` | typed models, generated from the schema |
| `crates/bshb-ha` | Home Assistant entities, values and commands (the one mapping) |
| `crates/bshb-hub` | live view of a controller: state, events, reconnects |
| `crates/bshb-py` | Python package `bshb` (PyO3) on top of `bshb-hub` |
| `crates/bshb-mqtt` | MQTT bridge with Home Assistant discovery |
| `custom_components/bshb` | Home Assistant integration (domain `bshb`) |

</details>

```sh
# Rust
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo xtask codegen --check      # models match the schema

# Home Assistant integration
uv venv .venv-ha --python 3.14
uv pip install -r requirements_test.txt maturin
(cd crates/bshb-py && maturin develop)
ruff format --check custom_components tests && ruff check custom_components tests
mypy && pytest
cargo xtask translations         # after changing strings.json or bshb-ha translations
```

Commits follow [Conventional Commits](https://www.conventionalcommits.org) with the crate as
scope (`feat(client)`, `fix(hass)`, …); releases are cut by release-please.

## Disclaimer

Provided **as is, without warranty** ([MIT license](LICENSE)); use at your own risk. Not
affiliated with or endorsed by Bosch.

## License

[MIT](LICENSE)
