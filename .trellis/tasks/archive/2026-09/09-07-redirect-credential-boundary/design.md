# Design

## Boundary and mechanism

Use URL scheme, host, and port_or_known_default for origin identity. Update authorization eligibility monotonically across the full redirect chain. Preserve separate per-hop URL/DNS/redirect limits; audit the AI private-network allowance consumer before changing shared origin semantics. Do not expand this task into a generalized header policy. Tests must observe actual constructed requests or existing injected transport seams, using dummy credentials; a boolean-only test cannot establish header behavior.

## Owned files

- src-tauri/src/services/network_safety.rs
- src-tauri/src/services/ai.rs
- src-tauri/src/services/evaluation.rs
- .trellis/spec/cross-layer/prompt-evaluation-loop.md

## Scheduling

First application change. Serial ownership of evaluation.rs precedes evaluation-rekey-consistency and matrix-cancel-terminal.

## Harness and model allocation

Strong model in Codex or Claude Code owns origin/security review. Lower-cost execution may add deterministic fixtures after the request contract is fixed; keep security implementation and final review with the strong model.
The harness is not a model ranking. Verify model availability and actual account price before calling a choice cheaper. No billable comparative trial is required.

## Durable writeback

- .trellis/spec/cross-layer/prompt-evaluation-loop.md
Applicability: application invariants apply to all five tools; native adapter details apply only to the named tools. Project docs remain the source of truth. No user-global skill or team-vault update is included in this execution target.

## Rollback and limits

Revert only this child's patch before delivery if a required invariant fails. Preserve other children and all unrelated user data. No compatibility shim or database migration is introduced. Missing native/provider/CI evidence remains UNVERIFIED.

