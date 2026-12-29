# Repository Code Map

Use this map for navigation and search routing. Behavioral rules, required
commands, and safety constraints live in `AGENTS.md`.

## Top-Level Routing

- `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`: workspace packages,
  shared release version, locked graph and Rust toolchain. `justfile` owns
  development, verification, installation and packaging commands.
- `native/`: NSH desktop on GPUI Fast. `native/release_graph.py` checks the
  desktop and helper dependency graphs. `native/vendor/` contains the
  reviewed Windows renderer.
- `crates/core/`: typed operations, services, storage, ownership and helper
  protocol. `crates/helper/` builds the local helper executable.
- `native/package/`: Windows, macOS and Linux builders. `native/fixtures/`,
  `native/capture/` and `native/update/` contain test data generation, window
  checks and update replay. [Historical evidence](docs/history/evidence/index.json)
  records earlier runs, not the status of the current build.
- `skills/prompthub/SKILL.md`: natural-language routing for the installed skill.
  `skills/prompthub/scripts/invoke.py` discovers the matching desktop helper from
  any working directory. Start with [installation and usage](skills/prompthub/README.md).
  The package keeps trigger and output fixtures in `evals/`, and Codex, native
  desktop and tray evidence in [native acceptance](skills/prompthub/reports/native-acceptance.md).
- `docs/harness-workflows.md`: instruction discovery, local adapters and
  verification. `scripts/check-harness-contracts.py` checks imports and paths.
- `.trellis/index.md`: knowledge catalog for specs, research and project docs.
- `ref/PromptHub/`: read-only Electron reference, excluded from the build.

## Desktop (`native/src/`)

- `main.rs`, `startup.rs`, `workbench.rs`: window, library ownership and
  navigation. `workbench/commands.rs` handles prompt lookup, actions and
  shortcut settings. `workbench/input.rs` routes window-level gestures.
- `library/`, `publication.rs`, `prompt_list/`, `return_point.rs`: paged
  search, stale results, favorites, folders, tags, batch actions and list/grid focus.
- `editor/`, `copy.rs`, `privacy.rs`: text and Chat drafts, variables,
  references, clipboard usage and locking. `editor/form/history.rs` compares
  and restores revisions. `editor/form/playground/` covers profiles, runs,
  test sets, evaluation matrices, review and labels.
- `dashboard.rs`, `preferences.rs`, `design.rs`, `locale.rs`: local-day usage,
  appearance, reading controls and the seven catalogs in `native/locales/`.
- `transfer.rs`, `transfer/bundle.rs`, `maintenance.rs`: connection tests,
  ZIP export, portable bundles, backups and data directory handoff.
- `window.rs`, `tray.rs`, `shortcuts.rs`, `system.rs`: closing, activation
  and OS facilities. `updates.rs` displays availability; `update/` handles
  signed package verification and activation.

## Core (`crates/core/src/`) and helper

- `commands/startup.rs`, `ownership/`, `state.rs`: library selection,
  process claims, admission and leases. `commands/data_path.rs` and
  `services/data_path.rs` coordinate data directory handoff.
- `commands/`, `services/`, `models/`: operation entrypoints, domain logic
  and data types. Start at `services/evaluation.rs` for profiles, chat
  rendering, provider adapters, immutable runs, evaluators and review.
- `storage/mod.rs`: search for `SCHEMA_SQL` for SQLite tables and indexes.
  `storage/existing.rs` handles existing libraries. `storage/fts.rs` owns
  full-text search.
- `error.rs`: search for `ErrorCode` and `as_str` for stable error strings.
  `services/network_safety.rs` owns outbound request policy.
- `crates/helper/src/main.rs`: executable entrypoint. Follow `helper/mod.rs`
  to `helper/protocol.rs`, `helper/ipc/` and `helper/offline.rs` for the
  request format, desktop dispatch and offline access. The Skill contract is
  in `skills/prompthub/references/protocol-v1.json`.

## Generated, Vendored, and Ignored Paths

Skip these during search and navigation. The rules about which of them must not
be edited live in `AGENTS.md`.

- `target/`: workspace build output, including the release pair under
  `target/release/`.
- `ref/`: read-only reference tree.
- `.agents/`, `.claude/`, `.codex/`, `.grok/`, `.kimi-code/`, `.omp/`: ignored
  adapters. Inspect only for agent workflow changes.
- `.trellis/workspace/`: developer journals.
- `.kiro/`, `.vscode/`: local editor state.
