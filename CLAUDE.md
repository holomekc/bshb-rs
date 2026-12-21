# bshb-rs – project guide for Claude

Rust client for the local API of the Bosch Smart Home Controller (SHC), a Home Assistant MQTT
bridge and a native Home Assistant integration. Must work for any SHC installation.

## Fixed rules
- **English only**: code, comments, docs, commit messages.
- **API knowledge comes from `schema/schema.json`**; no hand-written tables that duplicate it.
- **Tolerant reading, strict writing**: unknown enum values, fields, services and `@type`s never
  fail decoding; writes only touch fields the schema marks writable.
- **One mapping**: all Home Assistant entity logic lives in `bshb-ha`; the MQTT bridge and the
  HA integration only translate it (no second mapping in Python or in the bridge).
- **No private data** in the repository: no IPs, serials, MACs, passwords, certificates/keys,
  names or unsanitized recordings. Fixtures are sanitized.
- No `unwrap`/`expect`/`panic!` outside tests; errors typed with `thiserror`; clippy pedantic,
  exceptions via `#[expect(clippy::…, reason = "…")]`.

## How we work (plugin `flow`)
- The main session is the **control room**: chat request → skill `flow:requirement` → plan in
  `plans/` → area agents (`.claude/agents/`) → full check + commit → plan to `plans/archive/` →
  agent `flow:cleanup` updates the skills.
- **Specs are skills** (`.claude/skills/`, rules: skill `flow:spec`). **Loop** = skill `flow:tdd`.
- Area agents work in the main checkout on separate files and never commit; shared contracts
  (public types between crates) are set by the control room first.
- **The plan archive is off-limits** unless the user names it.
- **Quick checks per area:** `cargo nextest run -p <crate>` (or `cargo test -p <crate>`),
  `cargo clippy -p <crate> --all-targets -- -D warnings`; Python: `uv run ruff check`,
  `uv run pytest <file>`.
- **Full check before every commit (control room):** `cargo fmt --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
  `cargo deny check`, plus ruff/mypy/pytest once Python code exists; `cargo xtask codegen --check`.
- **Conventional commits** with crate scope: `feat(model)`, `fix(client)`, `test(ha)`,
  `feat(mqtt)`, `feat(hass)`, `ci:`, `docs:`, `chore:`.
- Build dir: copy `.cargo/config.toml.example` to `.cargo/config.toml` (one shared target dir);
  `cargo clean` after merging larger work.

## Skills
| Skill | For |
|---|---|
| `bshb-architecture` | crates, data flow, tolerant decoding, codegen – before changes across crates |
| `bshb-client` | TLS/verification, pairing, REST, long polling – work on the client crate |
| `bshb-ha-mapping` | services → HA entities, values, commands, translations |
| `bshb-mqtt` | MQTT bridge: topics, discovery, availability, config, Docker image |
| `bshb-hass` | native integration: `bshb-hub`, `bshb-py` wheel, `custom_components/bshb` flows, translations |
| `bshb-ops` | build, cross-compile, wheel, image, live test procedures (client, bridge, integration) |
