# Evergreen audit and five-harness alignment

## Goal

Review PromptHub Desktop and provide a prioritized, evidence-backed remediation plan for Claude Code, Codex, Grok Build, Kimi Code, and OMP. Preserve source authority, user data, approval boundaries, and native evidence limits.

## Authorization

On 2026-09-30 the user authorized inspection, existing test execution, failure diagnosis, planning artifacts, and parent/child task creation. The user requires a final plan before implementation. All nine tasks remain planning. No task.py start, product repair, commit, archive, push, release, install repair, trust change, or real-data operation is authorized.

## Baseline and Findings

Branch dev; HEAD bf3946cfa4de5fd6b0d7130be724f6dda3e49fb6. The initial tree contained 21 modified tracked Trellis files and an untracked reviews directory. The current audit preserves that tracked diff. Root CONTEXT.md is absent; existing code maps provide navigation.

- F1 / P1: Grok and Kimi ignore explicit launch permission opt-out; Grok named resume drops its session ID. Evidence: research/harness-audit.md H1/H2 and cli_adapter.py:468-474,553-554. T01 owns the repair.
- F2 / P1: Dashboard calendar-only input shifts one day in a negative UTC offset. Evidence: dates.ts:16-25, dates.test.ts:23, three timezone receipts. T02 owns the repair.
- F3 / P1: Current npm and Cargo advisory scans fail. Evidence: research/gate-analysis.md and raw advisory/dependency receipts. T03 owns reachability and remediation.
- F4 / P1: Portable import can return IO after committing imported rows. Evidence: portable.rs:1045-1048 and the actual-service synthetic probe. T04 owns returned-error atomicity.
- F5 / P1: Startup does not consume the configured data path. Evidence: lib.rs:42-48, data_path.rs:81-88 and the actual-service/startup-resolver probe. T05 owns path selection and a mandatory safe migration-handoff design gate.
- F6 / P2: Harness guidance and one marker assertion are stale. Evidence: research/harness-audit.md H3/H5. T06 owns durable project guidance and role-specific context rules.
- F7 / P2: The main gate omits harness and advisory checks. Evidence: justfile:136 and .github/workflows/ci.yml:4-6,46-47. T07 owns verification coverage.
- F8 / P2: Current toolchain and fresh-session acceptance are incomplete. PATH Codex is broken but the desktop binary works; PATH Trellis is older than the project. T08 owns a separately approved isolated verification plan and subsequent evidence.

F4/F5 probes use synthetic data and compiled service APIs. They do not establish native Tauri acceptance. Migration concurrency and crash atomicity are untested risks, not newly reproduced defects.

## Requirements

| ID | Required outcome | Owning children |
| --- | --- | --- |
| R1 | Inspect structure, instructions, key source paths, and source-of-truth boundaries. | T04, T05; shared research |
| R2 | Run existing gates and record commands, counts, first failures, and unrun controls. | T02, T03, T07, T08 |
| R3 | Trace failures to owning layers and separate facts, hypotheses, and untested behavior. | T01-T05 |
| R4 | Assign strong-model planning/review and bounded low-cost work by actual harness controls. | T01-T08 |
| R5 | Define priorities, owned files, acceptance criteria, order, and rollback boundaries. | T01-T08 |
| R6 | Align AGENTS/CLAUDE entrypoints, tool-specific adapters, context, permissions, and recovery. | T01, T06, T08 |
| R7 | Write approved decisions to project docs/specifications and label applicable tools. | T02, T04-T08 |

## Acceptance Criteria

- AC1: The persisted audit report links each finding to current source or a current command receipt. Initial failed receipts remain available.
- AC2: The current baseline records frontend 486 pass/1 fail, Rust 550 pass/1 ignored, Python 19 methods with five failure entries, and separate dependency scan results. It does not call the overall just ci gate successful.
- AC3: Every child has PRD, design, implementation plan, real context manifests, owned files, required checks, dependencies, and model-routing limits.
- AC4: Product code and the original tracked diff remain untouched in the audit turn; all tasks remain planning pending the user's final approval.
- AC5: Approved implementation passes all applicable child and integration gates without weakening tests, contracts, security policies, or advisory thresholds.
- AC6: Durable writeback identifies shared application contracts as applicable to all five harnesses and native controls as applicable only to the named harness.
- AC7: Unavailable supported-toolchain, native, hosted, fresh-session, and provider evidence remains explicit and open. T05 cannot begin a resolver-only implementation before handoff review; T08 authenticated/environment work requires its own concrete approval.

## Scope and Exclusions

In scope after approval: tracked adapter repair, calendar handling, compatible dependency remediation, import rollback, reviewed configured-path startup/handoff code, project guidance, and local/CI verification definitions.

Out of scope: actual user-data path migration, schema migrations, real backup deletion/restore, provider credentials or calls, trust bypass, global tool/skill repair, Basic Memory changes, installer/updater signing, deployment, push, PR creation, commit, or archival. T08 may propose exact isolated environment and session commands; their execution requires separate approval. Selected data paths retain the current SQLite-directory meaning; media/rule/backup/log topology changes require a new decision.
