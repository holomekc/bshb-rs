# 006 – CI and release on GitHub

Goal: GitHub builds, checks and releases bshb-rs on its own (bridge, Docker image, wheel, integration).

## Acceptance criteria
- [ ] `ci.yml` on push/PR runs the full check: fmt, clippy -D warnings, tests, cargo-deny,
      `cargo xtask codegen --check`, ruff, mypy, pytest (integration), translations check,
      actionlint, wheel build (abi3, x86_64 + aarch64, glibc + musl), Docker image build.
- [ ] `release.yml` with release-please: one version for workspace crates, `bshb` wheel and
      `custom_components/bshb/manifest.json` (requirement pinned to the same version).
- [ ] Release assets: bridge binaries (+ sha256), wheels + sdist, multi-arch image on ghcr.io;
      PyPI publishing via trusted publishing (`bshb`, name free).
- [ ] Release PR is NOT auto-merged; the first release happens when the user merges it.
- [ ] Dependabot (cargo, pip, github-actions, docker) with pinned action SHAs as in wism.
- [ ] actionlint clean; nothing in workflows refers to private data or research sources.

## Steps
- [x] 0. CI agent ported `.github/` (actionlint clean, nothing committed yet).
- [ ] 3. model: move the schema inside a crate so the sdist builds (`include_str!` points outside `bshb-ha`); drop unused workspace dep `bshb-model`.
- [ ] 4. hass: fix the 22 `mypy.stubtest bshb` mismatches and add stubtest to CI.
1. CI agent (general-purpose, owns `.github/`, `release-please-config.json`,
   `.release-please-manifest.json`, `CHANGELOG.md`): port wism's `.github/` to bshb-rs, adapt
   crate/package names and checks; drop wism-only jobs; leave out release automerge.
2. Control room: actionlint + review, commit `ci:`, push, watch the first run on GitHub.

## Decisions
- Mirror wism (same tooling, pinned SHAs) – one way of working across both projects.
- No publishing while the repo is private: release PR waits for a manual merge.
- PyPI trusted publisher and branch ruleset are set up by the user when going public.
