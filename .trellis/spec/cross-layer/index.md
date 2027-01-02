# Cross-Layer Development Guidelines

## Pre-Development Checklist

- Read [the code map](../../../code_map.md), [desktop rules](../../../native/AGENTS.md)
  and [core and helper rules](../../../crates/AGENTS.md) for the affected paths.
- The NSH desktop on GPUI Fast owns views, worker dispatch and OS integration.
  Call typed operations in `crates/core/src/commands/` directly. Keep admission,
  authorization and readiness there, business rules in `services/`, and SQLite
  schema, migrations and snapshots in `storage/`. Preserve `AppError` codes.
- `crates/helper/` is the installed skill's one-request console. Its protocol
  and online/offline dispatch live in `crates/core/src/helper/`. Keep both
  crates independent of windowing libraries. Check both routes when changing
  shared operations; the console is not a general desktop API.
- Use [the relevant guide](../guides/index.md) and the contracts below.

## Guidelines Index

| Guide | Description | Status |
|-------|-------------|--------|
| [Domain Retirement](./domain-retirement.md) | Non-destructive removal of an application-managed domain | Filled |
| [Prompt Library Foundations](./prompt-library-foundations.md) | Paging, migrations, immutable revisions, portable bundles, private prompts, and copy usage | Filled |
| [Prompt Evaluation Loop](./prompt-evaluation-loop.md) | Chat definitions, encrypted profiles, runs, evaluators, matrices, cache, and labels | Filled |
| [Window Close and Tray](./window-close-tray.md) | Persisted closeAction, shared hide/quit, tray restore, single-instance | Filled |
| [Dashboard Stats](./dashboard-stats.md) | `dashboard_stats`, `prompt_usage_events` (schema v8), shared day basis, remainder-bucket discriminators | Filled |
| [Harness Contracts](./harness-contracts.md) | Five-tool instructions, context, argv, model and evidence boundaries | Filled |
| [Data Directory Startup and Handoff](./data-path-startup.md) | Stable pointer, operation admission, consistent snapshot, rollback and read-only restart interval | Filled |
| [Local Desktop Helper](./data-path-startup.md#local-desktop-helper) | Eight actions, online/offline ownership and write receipts. The [installed skill](../../../skills/prompthub/SKILL.md) routes user intent. [Native evidence](../../../skills/prompthub/reports/native-acceptance.md) records Codex, desktop and tray coverage. | Filled |

## Quality Check

One root Cargo workspace covers `native`, `crates/core` and `crates/helper`.
Use the root `rust-toolchain.toml` (1.100.1), `Cargo.lock` and
`workspace.package.version`. Run locked Cargo commands from the repository
root. Use `just help` for recipes, `just fmt` to format, `just check` and
`just test` for checks and tests, and `just ci` for the workspace gate.
For focused iteration, use `cargo test --locked -p prompthub-core <filter>`.

`just build` produces the matching release pair under `target/release/`.
`just install [output]` and `just package-windows output`,
`just package-macos output`, `just package-linux output runtime` are separate
from validation. Build, packaging, installed behavior, signing and update
activation require separate evidence. Never use [just dev](./data-path-startup.md#development-launch)
as a disposable test: it can write to the user's library.

Write documentation and code comments in English.
