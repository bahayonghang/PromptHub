# Honor harness adapter permission and resume arguments

## Goal

Dormant Grok/Kimi command construction must honor explicit permission and named-session parameters before future reuse.

## Confirmed evidence

Priority: P2. Source: .trellis/scripts/common/cli_adapter.py:454; .trellis/scripts/common/cli_adapter.py:458; .trellis/scripts/common/cli_adapter.py:534.
See the root research/audit.md for evidence level and baseline results. Current task status remains planning.

## Requirements

- R1：Dormant Grok/Kimi command construction must honor explicit permission and named-session parameters before future reuse.
- R2：Preserve existing contracts outside this child and verify the correction with focused, meaningful checks.
- R3：Record the approved invariant and tool applicability in the owning project documentation after validation.

## Acceptance Criteria

- [ ] AC1（R1，R2）：For Grok/Kimi skip_permissions=False produces no --yolo; True preserves the explicit opt-in behavior.
- [ ] AC2（R1，R2）：Grok resume passes the exact requested session ID via --resume instead of selecting the most recent session.
- [ ] AC3（R1，R2）：Tests validate argument arrays without running any model CLI; existing other-platform arrays do not change.
- [ ] AC4（R2）：All checks in implement.md pass, or unavailable external acceptance remains explicitly pending; no unsupported success claim.
- [ ] AC5（R3）：The owning project guide/spec records the accepted behavior and relevant tools after execution.

## Scope and authorization

This turn creates planning artifacts only. Implementation requires approval of the current root plan. No real credentials, schema changes, external writes, commits, global installation, or task activation.
No generated command is executed; no live resume or auto-approval session is authorized.
