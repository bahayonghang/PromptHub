# Repository Code Map

Use this map for navigation and search routing. Behavioral rules, required
commands, and safety constraints live in `AGENTS.md`.

## Top-Level Routing

- `src/` — React/TypeScript frontend; start here for UI, state, i18n, and the
  Runtime Bridge. See `src/code_map.md`.
- `crates/core/` — shared typed operations, services, storage and SQLite schema.
- `native/` — opt-in Windows Rust host with its own lockfile and compiler. `src/main.rs` opens the GPUI Fast window, `src/library.rs` binds NSH, and `src/publication.rs` fences reads.
- `crates/helper/` — standalone helper executable and process tests.
- `src-tauri/` — Runtime Bridge adapters and OS integration. See `src-tauri/code_map.md` for all three Rust packages.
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
- `src/runtime/index.ts` — Runtime Bridge: the only path from frontend to backend.
- `src-tauri/src/lib.rs` — `run()` builds the Tauri app and registers every
  command in `invoke_handler!` (the full command list lives here).
- `src-tauri/src/main.rs` — thin binary entry calling `prompthub_lib::run()`.
- `src-tauri/tauri.conf.json` — window, bundle, and updater configuration.
- `crates/core/src/services/evaluation.rs` — profile revisions, chat rendering,
  provider adapters, immutable runs, evaluators, matrices, cache, and labels.

## Cross-Boundary Contract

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
- `target/` — workspace build output. `src-tauri/target/` holds bundle sidecars.
- `src-tauri/gen/schemas/` — Tauri-generated ACL/capability schemas; regenerated on build.
- `node_modules/` — installed dependencies.
- `ref/` — read-only Electron reference tree; gitignored, excluded from the build.
- `.agents/`, `.claude/`, `.codex/`, `.grok/`, `.kimi-code/`, `.omp/` — local
  generated Trellis adapters (gitignored). Reconstruct from
  `docs/harness-workflows.md`. Inspect only for agent workflow changes; do not
  treat as application source.
- `.trellis/workspace/` — per-developer journals/session traces.
- `.kiro/`, `.vscode/` — local editor state.
