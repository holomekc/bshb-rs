---
name: bshb-mqtt
description: The MQTT bridge bshb-mqtt - topic layout, Home Assistant MQTT discovery, availability, removal, config keys, engine and Docker image. Read when working on the bridge or its topics, config or image.
---

# bshb-mqtt (`crates/bshb-mqtt`)

Daemon: controller (client crate) + `bshb-ha` mapping → retained MQTT state and HA discovery; HA commands back to the controller. Depends on `bosch-smart-home-bridge` and `bshb-ha` only (not `bshb-hub`). User docs (run, Docker, topic table): `README.md`.

## Topics (`src/topics.rs`, layout in its module doc)
| Topic | Content | Retained |
|---|---|---|
| `<base>/bridge/state` | `online`/`offline`; MQTT last will | yes |
| `<base>/bridge/info` | version, controller version, counts (only `bridge_info = true`) | yes |
| `<base>/<node>/availability` | `online`/`offline` of one controller device | yes |
| `<base>/<node>/<key>` | entity state (`ON`/`OFF`, number, text, JSON for climate/cover/light; `None` = unknown) | yes, events no |
| `<base>/<node>/<key>[/<sub>]/set` | command; `sub` = `temperature`, `mode`, `preset`, `position` | no (retained commands ignored) |
| `<prefix>/<component>/<base>/<object>/config` | discovery config | yes |
| `<prefix>/status` | HA birth message, subscribed when discovery is on | - |

`<node>` = device id, `<key>` = `<service>_<role>`, `<object>` = unique id; all sanitized (char outside `[A-Za-z0-9_-]` → `_`). Defaults: base `bshb`, prefix `homeassistant`. Everything QoS 1.

## Discovery (`src/discovery.rs`)
- One retained config per entity, each with the full `device` block: identifiers `bshb_<device id>`, `via_device` `bshb_<root device id>`, model/serial/sw/suggested area from `bshb-ha::ha_device`.
- `unique_id` = `bshb_` + the `bshb-ha` unique id (stable, never change). `name: null` for the device's main feature, else the translated display name (`homeassistant.language`, `en`/`de`).
- Availability: `[bridge/state, <node>/availability]`, mode `all`; controller-level entities (scenarios, user-defined states) only the bridge topic. Extra entity: bridge connectivity binary sensor `bshb_<controller>_bridge` (diagnostic).
- Each render yields the full retained set; topics published before but not rendered now get an empty retained payload (removed/deleted devices, stale configs from earlier runs seen via `<prefix>/+/<base>/+/config`).
- Birth `online` → republish everything; `offline` ignored. Every MQTT (re)connect republishes.

## Engine (`src/engine.rs`, `src/daemon.rs`)
- Traits `Controller` (`snapshot`, `execute`; real impl over the client) and `Publisher` (rumqttc). Tests use `FakeController`/`FakePublisher` (`tests/support/`).
- Loop: shutdown (Ctrl+C/SIGTERM) | controller events | MQTT events | 10 s retry tick. `Subscribed` → full refresh (re-read all documents); poll error → refresh on next tick; event → `Changed` (publish diffs) / `NeedsRefresh` / `Ignored`.
- Refresh failure → bridge `offline`. Only changed topics are republished; failed publishes are retried on the next sync; failed commands are logged, not retried.
- Command: `set` topic → `Topics::parse_command` → route (commandable platforms only) → `command::parse` → `HaCommand` → `bshb_ha::command` → requests executed in order.
- Shutdown: bridge `offline`, close the controller event stream, MQTT disconnect (5 s timeout).
- MQTT reconnect: backoff 1 s doubling to 60 s; keep-alive 30 s, clean session.

## Config (`src/config.rs`, example `bshb-mqtt.example.toml`)
Precedence CLI > env (`BSHB_*`) > TOML file (`-c`/`BSHB_CONFIG`) > defaults; unknown keys rejected; secrets redacted in `Debug`.
- top: `log_level` (`RUST_LOG` wins).
- `[shc]`: `host` (required), `cert_file`/`key_file` (default `bshb-client-cert.pem`/`bshb-client-key.pem`, relative to CWD), `system_password` (pairing only), `tls` = `bosch-root-ca` (default) | `insecure`, `client_name` (default `bshb-mqtt`).
- `[mqtt]`: `url` (`mqtt[s]://[user[:pw]@]host[:port]`), or `host`/`port`/`username`/`password`/`tls` (explicit beats URL), `ca_file` (default: bundled public roots), `client_id`, `base_topic`, `bridge_info`.
- `[homeassistant]`: `discovery`, `discovery_prefix`, `language`.
- Subcommands: `run` (default), `pair` (creates the certificate if missing, needs the system password; key 0600 on Unix).

## Docker image (`crates/bshb-mqtt/Dockerfile`)
Build stage `rust:1-alpine` (native musl `cargo build --release --locked`), runtime `scratch`: static binary `/bshb-mqtt`, user 65534, `WORKDIR`/`VOLUME /data` (relative cert/key paths land there), `CMD ["run"]`; root CAs compiled in. Build commands: skill `bshb-ops`.

## Tests
`tests/engine.rs` (fakes), `tests/discovery.rs`: snapshot `tests/snapshots/discovery.json` (rewrite with `UPDATE_SNAPSHOTS=1`, review the diff) plus consistency checks; fixture = `bshb-ha` installation fixture.
