# T06: Durable five-harness guidance

## Goal

Durable five-harness guidance. Parent requirements: R4, R6, R7. Priority: P2.

## Confirmed Finding

The guide is scoped to beta.3; project beta.4 and current native Kimi routing differ. Current aliases make a literal-marker assertion obsolete.

## Scope

- `docs/harness-workflows.md`
- `AGENTS.md`
- `CLAUDE.md`
- `src/AGENTS.md`
- `src/CLAUDE.md`
- `src-tauri/AGENTS.md`
- `src-tauri/CLAUDE.md`
- `README.md`
- `README.en.md`
- `.trellis/scripts/tests/test_workflow_phase.py`
- `.trellis/spec/cross-layer/harness-contracts.md (new)`
- `.trellis/spec/cross-layer/index.md`

## Acceptance Criteria

- T06-AC1: All five tools have entrypoint, context route, model selector, permission boundary, review role, fallback and evidence status.
- T06-AC2: Nested CLAUDE imports resolve to sibling AGENTS without duplicated application rules.
- T06-AC3: Tests cover aliases and canonical IDs, fail on heading-only output and missing dispatch guards.
- T06-AC4: Current Kimi custom-agent routing, approval semantics, version drift and historical receipts are explicit.
- T06-AC5: Approved contracts have applicability labels and deterministic checks.
- T06-AC6: Research, implement and check fallbacks match each native role; historical skills-only Kimi claims and uniform OMP model-field claims are removed or dated.

## Authorization and Exclusions

Keep this task in planning. Approval of the final parent plan is required before task.py start. Preserve pre-existing changes. No commit, archive, push, release, live credentials, or production data operation is included.

Live parent permissions can override Codex role defaults. trellis-check self-fixes; review needs explicit read-only authority.
