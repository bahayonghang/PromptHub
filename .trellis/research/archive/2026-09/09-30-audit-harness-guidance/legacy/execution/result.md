# T06 implementation and review result

Date: 2026-09-30. Status: approved documentation and regression scope delivered.
Independent review is complete. The parent records aggregate supported-toolchain
acceptance separately. No commit, archive or native harness session ran.

## Delivered contracts

- docs/harness-workflows.md defines entrypoints, role context, model selection,
  permissions, review authority, recovery and evidence limits for Claude Code,
  Codex, Grok Build, Kimi Code and Oh My Pi (OMP). The September 7 guide remains
  available as a dated historical receipt in guide-2026-09-07.md.
- Root and nested AGENTS.md files keep the shared application rules. Root and
  nested CLAUDE.md imports resolve to sibling AGENTS.md files. The refreshed
  guide identifies generated adapter routes and version drift separately.
- README.md and README.en.md describe the new deterministic gates, weekly
  dependency audit and native/hosted acceptance limits.
- .trellis/spec/cross-layer/harness-contracts.md records executable shared
  rules, applicability and checks. The cross-layer index links that contract.
- Calendar-label and portable-import contracts are recorded in
  dashboard-stats.md and prompt-library-foundations.md respectively.
- The phase regression suite resolves canonical IDs before filtering display
  labels, retains dispatch/task guards and covers explicit Codex inline mode.

## Verification

The original phase suite failed one of 11 methods because the assertion
prohibited valid display aliases. The updated 11-method suite and five public
phase invocations pass. test-result.md retains the exact failure, repair and
parser boundaries. The independent reviewer reran all 11 phase methods and the
8 adapter methods, instruction structure, actionlint and scoped whitespace
checks. All passed.

The review corrected OMP plan auto-approval guidance, qualified the historical
Grok plan/explore shell claim as currently unverified, and made instruction
paths explicit. Product source was unchanged during those corrections.
See ../../09-30-evergreen-five-harness-audit/execution/strong-review.md.

## Acceptance and remaining limits

T06-AC1 through T06-AC6 pass at their documented static/source/unit boundaries.
Fresh native discovery, model resolution, hooks, permission behavior and resume
remain unverified. The stale Kimi generated meta reference, PATH Codex launcher
and Trellis reconstruction need separate environment scope. No global skill or
Basic Memory modification was made.

Strong planning and review remain required for permission contracts, advisory
reachability, SQLite/filesystem rollback and data-path handoff. Bounded fixtures,
approved documentation and exact package/CI edits can use a verified cheaper
model with fixed inputs and acceptance checks. The guide distinguishes harness
capability from model cost and does not claim a billing comparison.
