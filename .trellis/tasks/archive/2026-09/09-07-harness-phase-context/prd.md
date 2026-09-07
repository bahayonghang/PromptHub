# Restore Claude, Kimi, and OMP phase context

## Goal

All five canonical platform IDs must receive their required planning, implementation, and review instructions.

## Confirmed evidence

Priority: P1. Source: .trellis/scripts/common/workflow_phase.py:136; .trellis/workflow.md:383; .trellis/workflow.md:475; .trellis/workflow.md:530.
See the root research/audit.md for evidence level and baseline results. Current task status remains planning.

## Requirements

- R1：All five canonical platform IDs must receive their required planning, implementation, and review instructions.
- R2：Preserve existing contracts outside this child and verify the correction with focused, meaningful checks.
- R3：Record the approved invariant and tool applicability in the owning project documentation after validation.

## Acceptance Criteria

- [ ] AC1（R1，R2）：claude, codex, grok, kimi, and omp each retain required context-manifest and dispatch instructions in phases 1.3, 2.1, and 2.2.
- [ ] AC2（R1，R2）：Codex auto and inline routes remain distinct; inline skips dispatch and uses its established before-dev/check route. Opening and closing platform markers remain balanced.
- [ ] AC3（R1，R2）：Regression probes fail on the current baseline's heading-only output and pass after the minimal marker correction.
- [ ] AC4（R2）：All checks in implement.md pass, or unavailable external acceptance remains explicitly pending; no unsupported success claim.
- [ ] AC5（R3）：The owning project guide/spec records the accepted behavior and relevant tools after execution.

## Scope and authorization

This turn creates planning artifacts only. Implementation requires approval of the current root plan. No real credentials, schema changes, external writes, commits, global installation, or task activation.
No model sessions need launching. Exit code alone is not acceptance; inspect actual emitted role/context instructions. No external generator or user-global tooling edits.
