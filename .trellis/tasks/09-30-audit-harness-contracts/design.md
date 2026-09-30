# T01: Harness permission and named-session contracts: design

## Owning Boundary and Contract

Keep CLIAdapter as the argv authority. The existing default skip_permissions=True stays unchanged. Approved launch-policy proposal: Grok 1.0.45 false -> no approval flag; true/default -> --always-approve. Kimi 2.0.0 false -> no mode flag; true/default -> --yolo (Ask When Needed), never automatic promotion to --auto (Never Ask). This intentionally replaces the obsolete Grok --yolo prescription. build_resume_command has no permission parameter: preserve that API and emit --resume with the exact Grok session ID and no added approval flag. Preserve other platforms. Test arrays and help only; live mode acceptance belongs to a separately approved T08 session plan.

## Dependencies

T01 focused adapter acceptance precedes T06 marker repair. The final aggregate Python suite must pass after both; a known T06 failure is not a reason to change unrelated marker code in T01.

## Model and Harness Routing

Strong models plan and review every child. Codex and Claude Code are preferred for cross-layer source review and deterministic command evidence. Grok plan/explore can review contracts with explicit context; execution needs a shell-capable role. Kimi and OMP follow the local role declarations and static source described in harness-audit.md; native role/context acceptance remains UNVERIFIED. Select a cheaper model only after checking account availability and price.

An executor may apply the approved argv table and tests to these two files.

## Compatibility and Rollback

Strong review owns permission semantics. Do not patch ignored generated adapters or change trust. Keep first-failure evidence. Revert only child-owned changes if needed; do not reset the working tree. Unapproved API, schema, trust, permission-default, or data-topology changes reopen review.
