# T03: Dependency advisories and reachability: design

## Owning Boundary and Contract

Select minimal compatible updates from current advisory and dependency evidence. Prefer lockfile-only updates where constraints permit. Review quick-xml transitive owners before changing Tauri dependencies. Keep Node 22 and Rust 1.88. Triage all informational warnings. No blanket allowlist or audit fix --force. If no compatible remediation exists, present the upstream constraint and scoped exception for separate approval.

## Dependencies

Exact supported-toolchain preparation is in T08. T07 integrates the security gate.

## Model and Harness Routing

Strong models plan and review every child. Codex and Claude Code are preferred for cross-layer source review and deterministic command evidence. Grok plan/explore can review contracts with explicit context; execution needs a shell-capable role. Kimi and OMP follow the local role declarations and static source described in harness-audit.md; native role/context acceptance remains UNVERIFIED. Select a cheaper model only after checking account availability and price.

Only execute an approved package/version list and collect logs. Do not delegate exception approval.

## Compatibility and Rollback

Security reachability, upstream upgrades, exceptions, and MSRV changes require strong review. Keep first-failure evidence. Revert only child-owned changes if needed; do not reset the working tree. Unapproved API, schema, trust, permission-default, or data-topology changes reopen review.
