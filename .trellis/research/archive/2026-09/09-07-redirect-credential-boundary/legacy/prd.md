# Preserve redirect credential boundaries

## Goal

Authorization must never be restored after crossing origin, and effective port is part of origin.

## Confirmed evidence

Priority: P1. Source: src-tauri/src/services/network_safety.rs:115; src-tauri/src/services/ai.rs:229; src-tauri/src/services/evaluation.rs:790.
See the root research/audit.md for evidence level and baseline results. Current task status remains planning.

## Requirements

- R1：Authorization must never be restored after crossing origin, and effective port is part of origin.
- R2：Preserve existing contracts outside this child and verify the correction with focused, meaningful checks.
- R3：Record the approved invariant and tool applicability in the owning project documentation after validation.

## Acceptance Criteria

- [ ] AC1（R1，R2）：Same-origin and explicit default-port redirects retain expected authorization; host, scheme, or effective-port changes drop it.
- [ ] AC2（R1，R2）：A-to-B-to-B and A-to-B-to-A chains never restore credentials, in both AI and evaluation request paths; existing SSRF denial cases still pass.
- [ ] AC3（R2）：All checks in implement.md pass, or unavailable external acceptance remains explicitly pending; no unsupported success claim.
- [ ] AC4（R3）：The owning project guide/spec records the accepted behavior and relevant tools after execution.

## Scope and authorization

This turn creates planning artifacts only. Implementation requires approval of the current root plan. No real credentials, schema changes, external writes, commits, global installation, or task activation.
If the existing HTTP test seam cannot exercise both paths without weakening SSRF, add the smallest injected request/transport seam needed for these tests; no real provider, public listener, or credentials.
