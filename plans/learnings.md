# Learnings (for flow:cleanup)

- Shared target dir across several checkouts: cargo does not rebuild a test binary when only the checkout path differs; `env!("CARGO_MANIFEST_DIR")` then points to a removed worktree (fixture tests fail with "path not found"). Fix: touch the test file. Avoid parallel checkouts on one target dir.
- Live test of the bridge: run the release binary locally with a TOML config pointing at an existing paired client certificate; afterwards clear retained topics (`homeassistant/+/bshb/+/config`, `bshb/#`) by publishing empty retained messages.
- Live test of the integration: install the musllinux aarch64 abi3 wheel with `pip install --no-deps` inside the HA container, copy `custom_components/bshb`, restart HA, add the entry via the "existing certificate" path. A container recreate drops the wheel.
- Wheel build: `maturin build --release --target aarch64-unknown-linux-musl --zig --compatibility musllinux_1_2` in `crates/bshb-py`.
- Python tests on Windows need local shims (fcntl/resource) not in the repo; Linux needs none.
