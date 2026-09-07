# Design

## Boundary and mechanism

Reconcile cancellation at the final matrix completion boundary instead of relying solely on the next iteration's pre-check. Reuse the existing cancellation terminal behavior for the parent and remaining pending/running cells. Treat an already persisted cancelled child as incompatible with parent success. Do not redesign retries, cache semantics, or failure counters. Use a barrier/notifier fake adapter rather than time sleeps, and cover both only-cell and final-cell cancellation.

## Owned files

- src-tauri/src/services/evaluation.rs
- .trellis/spec/cross-layer/prompt-evaluation-loop.md

## Scheduling

After redirect-credential-boundary and evaluation-rekey-consistency due to shared evaluation.rs and cross-layer spec.

## Harness and model allocation

Strong Codex/Claude reviewer owns terminal-state/counter semantics. A cheaper model can implement the bounded branch and deterministic regression after the contract is approved.
The harness is not a model ranking. Verify model availability and actual account price before calling a choice cheaper. No billable comparative trial is required.

## Durable writeback

- .trellis/spec/cross-layer/prompt-evaluation-loop.md
Applicability: application invariants apply to all five tools; native adapter details apply only to the named tools. Project docs remain the source of truth. No user-global skill or team-vault update is included in this execution target.

## Rollback and limits

Revert only this child's patch before delivery if a required invariant fails. Preserve other children and all unrelated user data. No compatibility shim or database migration is introduced. Missing native/provider/CI evidence remains UNVERIFIED.

