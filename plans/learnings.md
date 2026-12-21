# Learnings (for flow:cleanup)

## 006 CI/release (bshb-ops)
- `cargo xtask` is only an alias in the untracked `.cargo/config.toml`; CI and docs for CI use `cargo run --locked -p xtask -- <cmd>`.
- The sdist of `bshb` misses `schema/schema.json` (`bshb-ha` reads it via `include_str!("../../../schema/schema.json")`, outside the crate); maturin `include` rejects `..`. A wheel built from the sdist fails until the schema lives inside a crate. CI job `wheel` builds a wheel from the sdist to catch this.
- `mypy.stubtest bshb` reports 22 mismatches (e.g. `pair` defaults, `types.Platform` alias); not in CI until fixed.
- The bshb-mqtt Dockerfile compiles inside the build stage, so the release image builds arm64 under QEMU (slow); CI builds only amd64 and runs `--version`.
- actionlint locally: release binary from rhysd/actionlint + `shellcheck-py` in a scratch venv on `PATH` (otherwise the shellcheck rule is silently off). Shellcheck flags `cmd | grep -q` under pipefail (SC2337): use `grep -q … < <(cmd)`.
- [model] The schema moved to `crates/bshb-ha/schema.json` (only compile-time consumer; maturin packages path-dependency crates whole, so the `bshb` sdist now builds a wheel). xtask codegen reads it from there; skills still say `schema/schema.json` (architecture SKILL + references/codegen.md, ha-mapping SKILL) and `.github/workflows/ci.yml` step name "Generated models match schema/schema.json" -> bshb-architecture, bshb-ha-mapping
- [hass] PyO3 shows non-literal signature defaults (`"x".to_owned()`) as `...` to `inspect`/stubtest: take `&str` with a literal default and own it in the body; pyclasses need `@final` + `__new__` (not `__init__`) in the `.pyi`; a multi-value `Literal` alias in a `.py` module is a stubtest false positive (allowlist `crates/bshb-py/stubtest-allowlist.txt`) -> bshb-hass
- Releases publish: GitHub release (binaries, wheels, sdist), PyPI `bshb`, ghcr `bshb-mqtt`, crates.io `bshb-model` + `bosch-smart-home-bridge` (trusted publishing, environment `crates-io`). All other crates are `publish = false`; a new public crate must first be published once by hand (`cargo publish` with a short-lived token), then gets its trusted publisher on crates.io.
