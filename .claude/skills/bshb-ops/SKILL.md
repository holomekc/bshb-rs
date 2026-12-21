---
name: bshb-ops
description: Build, checks, cross-compiling with cargo zigbuild and the live test procedure against a real controller (examples pair/read). Read before building release artifacts, setting up a machine or testing live.
---

# bshb-ops

## Build setup
- Copy `.cargo/config.toml.example` to `.cargo/config.toml` (untracked) and point `target-dir` at one directory outside the repo: all worktrees share it. It also sets lean dev debug info and the alias `cargo xtask`.
- `cargo clean` after merging larger work (the shared target dir grows fast).
- TLS stack is rustls + ring: no OpenSSL, cmake or nasm needed, on any host.

## Checks
- Per crate: `cargo nextest run -p <crate>` (or `cargo test -p <crate>`), `cargo clippy -p <crate> --all-targets -- -D warnings`.
- Full (before every commit): `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny check` (`deny.toml`: permissive licenses only, add one deliberately), `cargo xtask codegen --check`; Python checks once Python code exists (`uv run ruff check`, mypy, pytest).

## Cross builds (`cargo zigbuild`)
- Needs `cargo-zigbuild` (`cargo install cargo-zigbuild`), a `zig` binary on `PATH` (on Windows: WinGet package `zig.zig`; the WinGet package folder may need adding to `PATH` manually) and the target via `rustup target add <triple>`.
- Example: `cargo zigbuild -p bosch-smart-home-bridge --release --target aarch64-unknown-linux-musl` (static binaries).

## Live test procedure (generic)
Never in automated tests; only by hand against a controller you own, on a trusted network. Keep certificates, keys, passwords and raw recordings out of the repo (`*.pem`, `recordings/`, `.env` are ignored; fixtures only sanitized).
1. Reachability without pairing: the `read` example prints `/public/information` (port 8446) first; a failure there means network/TLS, not pairing.
2. Pair (only if no client certificate exists yet):
   `BSHB_SYSTEM_PASSWORD=… cargo run -p bosch-smart-home-bridge --example pair -- <host> <out-dir> [--insecure]`
   Writes `client-cert.pem` and `client-key.pem` (key mode 0600 on Unix) before pairing, then retries 24 × 5 s while you hold the controller button until its lights flash. An existing certificate already registered at the controller (e.g. by another integration) can be reused instead.
3. Read + events:
   `cargo run -p bosch-smart-home-bridge --example read -- <host> <cert.pem> <key.pem> [--insecure] [--seconds N]`
   Prints information, device/service/room counts (fails if no devices), then streams events for N s (default 30) and unsubscribes. Trigger a device during the window to see `DeviceServiceData` events.
4. Debug: `RUST_LOG=bosch_smart_home_bridge=debug`. `--insecure` only for a controller whose certificate expired (see skill `bshb-client`).
5. New data for fixtures: sanitize (ids, serials, names, MACs, IPs) before it enters `crates/*/tests/`.

## Not yet covered
Wheels for `bshb-py` and the `bshb-mqtt` image are added here together with those crates.
