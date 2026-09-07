# Preserve cancelled matrix terminal state

## Goal

A matrix cancelled while its only or last cell is executing must not report parent success.

## Confirmed evidence

Priority: P2. Source: src-tauri/src/services/evaluation.rs:1319; src-tauri/src/services/evaluation.rs:1425; src-tauri/src/services/evaluation.rs:1463; src-tauri/src/services/evaluation.rs:2682.
See the root research/audit.md for evidence level and baseline results. Current task status remains planning.

## Requirements

- R1：A matrix cancelled while its only or last cell is executing must not report parent success.
- R2：Preserve existing contracts outside this child and verify the correction with focused, meaningful checks.
- R3：Record the approved invariant and tool applicability in the owning project documentation after validation.

## Acceptance Criteria

- [ ] AC1（R1，R2）：A paused fake provider in a single-cell matrix is cancelled, released, and leaves both the prompt run/cell and parent matrix cancelled.
- [ ] AC2（R1，R2）：Cancellation in the final cell of a multi-cell matrix preserves earlier successful cells and marks the parent cancelled; normal completion remains success.
- [ ] AC3（R1，R2）：Parent counters retain the existing completed/failed interpretation and emitted progress is consistent with persisted terminal state.
- [ ] AC4（R2）：All checks in implement.md pass, or unavailable external acceptance remains explicitly pending; no unsupported success claim.
- [ ] AC5（R3）：The owning project guide/spec records the accepted behavior and relevant tools after execution.

## Scope and authorization

This turn creates planning artifacts only. Implementation requires approval of the current root plan. No real credentials, schema changes, external writes, commits, global installation, or task activation.
No provider credentials or live HTTP are necessary. Keep existing partial-success and retry behavior outside cancellation unchanged.
