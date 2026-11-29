# Cross-Layer Development Guidelines

Use these specifications when a change spans frontend contracts, the Runtime
Bridge, Tauri commands/services, and persistent storage.

## Guidelines Index

| Guide | Description | Status |
|-------|-------------|--------|
| [Domain Retirement](./domain-retirement.md) | Non-destructive removal of an application-managed domain | Filled |
| [Prompt Library Foundations](./prompt-library-foundations.md) | Paging, migrations, immutable revisions, portable bundles, private prompts, and copy usage | Filled |
| [Prompt Evaluation Loop](./prompt-evaluation-loop.md) | Chat definitions, encrypted profiles, runs, evaluators, matrices, cache, and labels | Filled |
| [Window Close and Tray](./window-close-tray.md) | Persisted closeAction, shared hide/quit, tray restore, single-instance | Filled |
| [Dashboard Stats](./dashboard-stats.md) | dashboard.stats aggregation, prompt_usage_events (schema v8), shared day basis, remainder-bucket discriminators | Filled |
| [Harness Contracts](./harness-contracts.md) | Five-tool instructions, context, argv, model and evidence boundaries | Filled |
| [Data Directory Startup and Handoff](./data-path-startup.md) | Stable pointer, operation admission, consistent snapshot, rollback and read-only restart interval | Filled |
| [Local Desktop Helper](./data-path-startup.md#local-desktop-helper) | Six actions, online/offline ownership and write receipts. The [installed skill](../../../skills/prompthub/SKILL.md) routes user intent. [Native evidence](../../../skills/prompthub/reports/native-acceptance.md) records Codex, desktop and tray coverage. | Filled |

All documentation and comments in this repository are written in English.
