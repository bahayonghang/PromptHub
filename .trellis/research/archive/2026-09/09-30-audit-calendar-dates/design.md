# T02: Calendar labels and timestamp conversion: design

## Owning Boundary and Contract

Recognize exact YYYY-MM-DD labels before Date parsing. Continue local conversion for timestamp instants and preserve malformed-input fallback. Test in independent processes with process-scoped TZ. Do not change the host timezone or force UTC to conceal the failure.

## Dependencies

Independent of T01; complete before T07 integration.

## Model and Harness Routing

Strong models plan and review every child. Codex and Claude Code are preferred for cross-layer source review and deterministic command evidence. Grok plan/explore can review contracts with explicit context; execution needs a shell-capable role. Kimi and OMP follow the local role declarations and static source described in harness-audit.md; native role/context acceptance remains UNVERIFIED. Select a cheaper model only after checking account availability and price.

Good bounded low-cost candidate after the date contract is approved.

## Compatibility and Rollback

The production caller supplies ISO instants. Do not inflate the reproduced calendar-input bug into an unobserved production timestamp defect. Keep first-failure evidence. Revert only child-owned changes if needed; do not reset the working tree. Unapproved API, schema, trust, permission-default, or data-topology changes reopen review.
