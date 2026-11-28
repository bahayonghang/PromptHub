# Evergreen audit and five-harness remediation

## Goal

Keep PromptHub maintainable across Claude Code, Codex, Grok Build, Kimi Code, and Oh My Pi, using verified failure evidence and bounded implementation contracts. This deliverable is the approval-ready plan; implementation has not started.

## Background and confirmed facts

- Baseline: dev at f531ea7ec7cc67d175e1c985295fc3e62b291451, initially clean.
- Current just ci passes: 451 frontend tests, 522 Rust tests, one intentionally ignored live provider smoke test.
- Nine of fifteen phase-context probes omit required instructions for claude/kimi/omp despite exit 0.
- Historical CI focus failure is fixed. Source-confirmed application risks remain outside existing regression coverage.
- Full findings, commands, evidence levels, primary capability sources, and file/line anchors live in research/audit.md.

## Requirements

- R1：Inspect project structure, critical application paths, tests, CI, and canonical/project-specific tool instructions.
- R2：Run existing checks, record failures and ignored checks, and trace real failure workflows without modifying product behavior.
- R3：Provide version-scoped capability boundaries for all five harnesses and distinguish strong planning/review from bounded lower-cost execution.
- R4：Create prioritized child tasks with concrete owned files, requirements, acceptance criteria, dependencies, checks, and minimal correction mechanisms.
- R5：After approval and verification, write accepted invariants and tool applicability into canonical project docs/specs.
- R6：Keep this turn in planning, preserve unrelated work, and require explicit approval before activation or implementation.

## Acceptance Criteria

- [x] AC1（R1，R2）：research/audit.md identifies inspected boundaries, baseline SHA, executed gate results, failure causes, historical fixes, and missing evidence.
- [x] AC2（R3）：The audit contains all five native/local routes, source references, model-control limitations, and risk-based execution recommendations.
- [x] AC3（R4）：All eight children have PRD/design/implementation plans and real implement/check context; root/child links and requirement traceability pass structural review.
- [ ] AC4（R5）：Each approved child records its accepted invariant in its named project guide/spec with explicit tool applicability; no unapproved external knowledge write.
- [x] AC5（R6）：All tasks remain planning, no current task is activated, and changes are confined to audit/planning artifacts.
- [ ] AC6（R4，R5）：After approved execution, shared-file integration passes just ci plus focused workflow/adapter regressions; unavailable native/provider/minimum-toolchain evidence is reported separately and not represented as complete.

## Task map

- P1: 09-07-redirect-credential-boundary — Preserve redirect credential boundaries.
- P1: 09-07-evaluation-rekey-consistency — Serialize private evaluation writes with rekey.
- P1: 09-07-harness-phase-context — Restore Claude, Kimi, and OMP phase context.
- P1: 09-07-five-harness-guidance — Align five-harness project guidance and knowledge writeback.
- P2: 09-07-evaluation-input-drafts — Allow editable JSON input drafts.
- P2: 09-07-matrix-cancel-terminal — Preserve cancelled matrix terminal state.
- P2: 09-07-toolchain-ci-contract — Align supported toolchain and CI evidence.
- P2: 09-07-harness-adapter-arguments — Honor harness adapter permission and resume arguments.

## Scope

In scope: evidence collection, eight bounded remediation plans, native capability documentation, strong review, and approved project-doc/spec writeback.
Out of scope: broad rewrite, dependency upgrades, schema/data migration, real credentials, native UI automation, provider benchmarks, paid model calls, global installations, external generator changes, team-vault publication, commits, archive, push, and release.

## Proposed decisions for approval

- Use canonical platform IDs in workflow markers; no alias engine.
- Keep generated tooling directories ignored and document version-scoped reconstruction.
- Reuse the encryption mutex for synchronous key/DB boundaries; discard a private result with a terminal LOCKED failure if still locked at completion.
- Proposed supported toolchains: Node 22 and Rust 1.88, subject to exact-baseline CI evidence; do not install a global runtime during local work.
- Use project docs/specs as the durable writeback target for this scope. External skill-library or Basic Memory updates require a selected later target.

These decisions are explicit parts of the approval contract; no implementation is implied by creating this task tree.
