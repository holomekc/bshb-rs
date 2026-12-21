# bshb-rs — working agreements

Rust client for the local API of the Bosch Smart Home Controller (SHC) and, later, a
Home Assistant MQTT bridge. Must work for any SHC installation, not a single house.

## Crates

- `bshb-model` — pure, no I/O. Typed models generated from `schema/schema.json`
  (`cargo xtask codegen`); generated code is committed, never edited by hand.
- `bosch-smart-home-bridge` — the client: client certificate, pairing, mTLS, REST,
  long polling. Depends on `bshb-model`.
- `xtask` — developer tasks (codegen).
- later `bshb-mqtt` — bridge with Home Assistant MQTT discovery.

## Rules

- **English only**: code, comments, docs, commit messages.
- **TDD per feature**: failing test → minimal implementation → refactor → review
  (`/code-review` on the changed crate) → fix findings with tests first → commit.
- **Conventional commits** with the crate as scope, e.g. `feat(model): …`, `fix(client): …`.
- **Tolerant reading**: enums have an `Unknown(String)` fallback and parse case-insensitively;
  state fields are `Option`; no `deny_unknown_fields`, unknown fields are kept; unknown
  services and `@type`s decode to an `Unknown` variant with the raw JSON. Strict on encode.
- Boundaries are traits so logic is testable with fakes; network tests use local servers.
- No `unwrap`/`expect`/`panic!` outside tests; library errors are typed with `thiserror`.
- Lints are set for the workspace (clippy pedantic); justify exceptions with
  `#[expect(clippy::…, reason = "…")]`.
- `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and `cargo test` must pass.
- **No private data** in the repository: no IPs, serial numbers, MAC addresses, passwords,
  certificates/keys of real installations, names or unsanitized recordings.
- **API knowledge comes from `schema/schema.json`**. Do not add hand-written tables that
  duplicate it; update the schema instead. Personal rules live in `CLAUDE.local.md` (untracked).

## Build

Copy `.cargo/config.toml.example` to `.cargo/config.toml`: all worktrees share one target dir.
After merging a branch: remove its worktree and branch, then `cargo clean` once nothing builds.
