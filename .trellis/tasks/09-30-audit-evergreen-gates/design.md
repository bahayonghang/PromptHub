# T07: Evergreen verification gates: design

## Owning Boundary and Contract

Add deterministic harness/instruction checks and timezone regression coverage to the PR gate. Add independent public dependency-audit jobs with manual and weekly triggers so frontend failures do not hide security results. Retain Node22/Rust1.88, provision required Python/actionlint/audit tools explicitly, and use locked dependencies. Do not widen push triggers or use provider credentials. Structural checks operate on tracked files; local generated-adapter inspection remains separate. Creating YAML does not prove hosted execution.

## Dependencies

T01/T02/T03/T06 precede final gate integration; final product gate also follows T04/T05.

## Model and Harness Routing

Strong models plan and review every child. Codex and Claude Code are preferred for cross-layer source review and deterministic command evidence. Grok plan/explore can review contracts with explicit context; execution needs a shell-capable role. Kimi and OMP follow the local role declarations and static source described in harness-audit.md; native role/context acceptance remains UNVERIFIED. Select a cheaper model only after checking account availability and price.

Bounded workflow and test wiring after the exact commands and policy are approved; strong review checks omitted failures.

## Compatibility and Rollback

No push, PR creation, hosted dispatch or app automation is authorized. No silent audit exceptions. Keep first-failure evidence. Revert only child-owned changes if needed; do not reset the working tree. Unapproved API, schema, trust, permission-default, or data-topology changes reopen review.
