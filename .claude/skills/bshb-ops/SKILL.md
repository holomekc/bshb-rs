---
name: bshb-ops
description: Build, checks, cross builds, the bshb wheel and the bshb-mqtt image, and live test procedures (client examples, bridge, integration). Read before building release artifacts, setting up a machine or testing live.
---

# bshb-ops

## Build setup
- Copy `.cargo/config.toml.example` to `.cargo/config.toml` (untracked) and point `target-dir` at one directory outside the repo. It also sets lean dev debug info and the alias `cargo xtask`.
- Avoid several checkouts (worktrees) building into one target dir at the same time: cargo does not rebuild a test binary when only the checkout path changed, so `env!("CARGO_MANIFEST_DIR")` points to a removed worktree and fixture tests fail with "path not found". Fix: touch the test file.
- `cargo clean` after merging larger work (the shared target dir grows fast).
- TLS stack is rustls + ring: no OpenSSL, cmake or nasm needed, on any host.

## Checks
- Per crate: `cargo nextest run -p <crate>` (or `cargo test -p <crate>`), `cargo clippy -p <crate> --all-targets -- -D warnings`.
- Full (before every commit): `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (includes the xtask tests for `codegen --check` and `translations --check`), `cargo deny check` (`deny.toml`: permissive licenses only, add one deliberately), `cargo xtask codegen --check`; Python: `ruff check`, `python -m mypy` (`mypy.exe` in the uv venv fails: trampoline), `pytest` (root `tests/`) and `pytest crates/bshb-py/tests -p no:homeassistant -p no:socket -p no:pytest_homeassistant_custom_component` (the HA plugin blocks sockets).
- Python environment: see `README.md` (Development): uv venv with Python 3.14, `requirements_test.txt`, `maturin develop` in `crates/bshb-py`.
- Windows: `python` in Git Bash is the Store stub and hangs; use `.venv-ha/Scripts/python.exe`. Python scripts writing repo files: write bytes (text mode turns LF into CRLF); edited `.py` files can end up CRLF despite `eol=lf`: check with `file`.
- Windows: the Home Assistant test stack imports Unix-only modules (`fcntl`, `resource`); running it on Windows needs local stub modules that are not part of the repo. Linux/CI needs none.

## Cross builds (`cargo zigbuild`)
- Needs `cargo-zigbuild` (`cargo install cargo-zigbuild`), a `zig` binary on `PATH` (on Windows: WinGet package `zig.zig`; the WinGet package folder may need adding to `PATH` manually) and the target via `rustup target add <triple>`.
- Example: `cargo zigbuild -p bshb-mqtt --release --target aarch64-unknown-linux-musl` (static binary).

## Wheel (`bshb`)
In `crates/bshb-py`: `maturin build --release --target aarch64-unknown-linux-musl --zig --compatibility musllinux_1_2` → abi3 wheel (Python ≥ 3.13) for an aarch64 HA container (Alpine = musl). Other architectures: matching target (e.g. `x86_64-unknown-linux-musl`). Local development: `maturin develop`.

## bshb-mqtt image
From the repo root: `docker build -f crates/bshb-mqtt/Dockerfile -t bshb-mqtt .`; multi-arch with `docker buildx build --platform linux/amd64,linux/arm64 …` (the build stage compiles natively per platform). Run example: `README.md`; image layout: skill `bshb-mqtt`.

## Live tests (generic)
Never in automated tests; only by hand against a controller you own, on a trusted network. Keep certificates, keys, passwords and raw recordings out of the repo (`*.pem`, `recordings/`, `.env` are ignored; fixtures only sanitized). A client certificate already registered at the controller (e.g. by another integration) can be reused everywhere: no button press needed.

### Client examples
1. Reachability without pairing: the `read` example prints `/public/information` (port 8446) first; a failure there means network/TLS, not pairing.
2. Pair (only without a client certificate): `BSHB_SYSTEM_PASSWORD=… cargo run -p bosch-smart-home-bridge --example pair -- <host> <out-dir> [--insecure]` writes `client-cert.pem`/`client-key.pem` (key 0600 on Unix), then retries 24 × 5 s while you hold the controller button until its lights flash.
3. Read + events: `cargo run -p bosch-smart-home-bridge --example read -- <host> <cert.pem> <key.pem> [--insecure] [--seconds N]`: information, device/service/room counts (fails without devices), events for N s (default 30). Trigger a device during the window.
4. Debug: `RUST_LOG=bosch_smart_home_bridge=debug`. `--insecure` only for a controller whose certificate expired (skill `bshb-client`).

### Bridge (`bshb-mqtt`)
1. Run the release binary locally with a TOML config (`[shc] host`, `cert_file`/`key_file` of a paired certificate, `[mqtt] url` of a test broker).
2. Check in HA: devices/entities appear via discovery, states follow device changes, a switch/climate command reaches the controller, stopping the bridge marks entities unavailable (`bridge/state` = `offline`).
3. Afterwards clear the retained topics: publish empty retained messages to `<prefix>/+/<base>/+/config` and `<base>/#` matches (e.g. `mosquitto_sub -v --retained-only` to list, then empty `-r -n` publishes).

### Integration (`custom_components/bshb`)
1. Build the wheel (above), copy it into the HA container and `pip install --no-deps <wheel>` there; copy `custom_components/bshb` into the HA config directory; restart HA.
2. Add *Bosch Smart Home (local)* via the existing-certificate path (PEM certificate + key); check entities, live values and a command.
3. Recreating the HA container drops the wheel: install it again.

### New fixture data
Sanitize (ids, serials, names, MACs, IPs) before it enters `crates/*/tests/`.
