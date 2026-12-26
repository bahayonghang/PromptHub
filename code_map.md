# Repository Code Map

Use this map for navigation and search routing. Behavioral rules, required
commands, and safety constraints live in `AGENTS.md`.

## Top-Level Routing

- `src/` and `src-tauri/`: React frontend, Runtime Bridge and Tauri host.
  These remain the default desktop and recovery path on all platforms.
  See `src/code_map.md` and `src-tauri/code_map.md`.
- `crates/core/`: typed operations, services, storage, ownership and helper
  protocol shared by both hosts and the standalone `crates/helper/` executable.
- `native/`: opt-in Rust NSH/GPUI Fast candidate with its own lockfile,
  toolchain and tests. It calls core operations directly, without the bridge.
- `migration/native/`: replay inventory, fixture generator, presentation
  capture and `package/` builders for Windows, macOS and Linux.
  [Development and installed records](migration/native/evidence/index.json)
  are distinct. The [rollback index](migration/native/rollback.json) is not
  proof of retrieval. See [retirement gates](migration/native/README.md#reversible-retirement-48)
  and the [archive procedure](migration/native/README.md#archive-and-rollback).
- `skills/prompthub/SKILL.md` — natural-language routing for the installed skill.
  `skills/prompthub/scripts/invoke.py` discovers the matching desktop helper from
  any working directory. Start with [installation and usage](skills/prompthub/README.md).
  The package keeps trigger and output fixtures in `evals/`, and Codex, native
  desktop and tray evidence in [native acceptance](skills/prompthub/reports/native-acceptance.md).
- `docs/harness-workflows.md` — five-harness discovery, Trellis reconstruction,
  native capability limits, and verification evidence. Application rules stay
  in `AGENTS.md`.
- `.trellis/workflow.md` — task lifecycle, planning, implementation, and finish
  rules for Trellis-managed sessions.
- `.trellis/spec/` — project coding guidelines loaded for Trellis tasks; start
  here when updating durable AI-facing conventions.
- `.trellis/tasks/` — active and archived task artifacts, PRDs, and context.
- `ref/PromptHub/` — read-only Electron reference implementation; consult for
  intended behavior, never edit.
- `index.html` — Vite HTML entry; loads `src/main.tsx`.

## Key Entrypoints

- `src/main.tsx` — frontend bootstrap (theme + i18n + React root).
- `src/runtime/index.ts`: the React frontend's only path to Tauri.
- `src-tauri/src/lib.rs` — `run()` builds the Tauri app and registers every
  command in `invoke_handler!` (the full command list lives here).
- `src-tauri/src/main.rs` — thin binary entry calling `prompthub_lib::run()`.
- `src-tauri/tauri.conf.json` — window, bundle, and updater configuration.
- `crates/core/src/services/evaluation.rs` — profile revisions, chat rendering,
  provider adapters, immutable runs, evaluators, matrices, cache, and labels.

## Native candidate (`native/src/`)

- `main.rs`, `startup.rs`, `workbench.rs`: window, library ownership and
  navigation. `workbench/palette.rs` handles command search and actions.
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

## Tauri Runtime Bridge Contract

- Commands are named `domain.action` (e.g. `prompt.create`, `settings.get`) on
  the wire via `#[tauri::command(rename = "...")]`; the frontend calls them by
  that string through `runtime.invoke(...)`.
- Every command returns `CommandResult<T>` = `{ ok: true, data } | { ok: false, error }`.
  Frontend mirror: the `CommandResult<T>` type in `src/runtime/index.ts`.
- Events are named `domain:action` (e.g. `ai:stream-chunk`, `updater:status`);
  defined in `src-tauri/src/commands/events.rs`, subscribed via `runtime.on(...)`.

## Search Anchors

- `CommandResult` — the success/error envelope (both Rust and TS sides).
- `ErrorCode` / `as_str` — the stable error-code taxonomy in `crates/core/src/error.rs`.
- `createRuntimeBridge` — the bridge factory; `CAPABILITY_GATES` lists gated commands.
- `invoke_handler!` (in `lib.rs`) — the authoritative registry of every command.
- `SCHEMA_SQL` — the full SQLite DDL in `crates/core/src/storage/mod.rs`.
- `rename = "` — locate the wire name of any backend command.
- `evaluation.` / `evaluation:` — evaluation commands and progress events.

## Generated, Vendored, and Ignored Paths

Skip these during search and navigation. The rules about which of them must not
be edited live in `AGENTS.md`.

- `dist/` — Vite build output.
- `target/` and `native/target/`: workspace build outputs. `src-tauri/target/` holds bundle sidecars.
- `src-tauri/gen/schemas/` — Tauri-generated ACL/capability schemas; regenerated on build.
- `node_modules/` — installed dependencies.
- `ref/` — read-only Electron reference tree; gitignored, excluded from the build.
- `.agents/`, `.claude/`, `.codex/`, `.grok/`, `.kimi-code/`, `.omp/` — local
  generated Trellis adapters (gitignored). Reconstruct from
  `docs/harness-workflows.md`. Inspect only for agent workflow changes; do not
  treat as application source.
- `.trellis/workspace/` — per-developer journals/session traces.
- `.kiro/`, `.vscode/` — local editor state.
