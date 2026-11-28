# PromptHub evergreen and five-harness audit

Date: 2026-09-30 (America/Chicago). Status: audit complete; remediation pending approval.

## Decision summary

The current application gate fails. The current harness regression suite also fails. Two data-integrity/workflow defects were reproduced through actual compiled service APIs with synthetic data. The root and nested instruction imports are aligned, but the durable harness guide conflicts with current adapters and installed CLI behavior.

A parent task and eight child tasks were created. All remain planning. Product code, shared instructions, installed tools, and pre-existing tracked changes were not modified. The plan reserves strong-model decisions for permissions, security, transactions, data paths, and final review. Bounded implementation may use a cheaper model only after checking account availability and price.

## Evidence and limits

- Branch dev; HEAD bf3946cfa4de5fd6b0d7130be724f6dda3e49fb6.
- Before audit: 21 modified tracked Trellis files and one untracked reviews directory. evidence/baseline-status.txt and baseline.patch preserve the initial state.
- evidence/preservation-check.json confirms the original tracked diff is unchanged and the product diff is empty.
- Current local tools: Node26.7.0, npm12.1.0, Rust/Cargo1.98.0, Python3.14.7. Project/CI requires Node22 and Rust1.88. Exact supported-toolchain acceptance remains open.
- Source inspection covered code maps, root/nested instructions, Runtime Bridge, Tauri commands, services, startup, storage, portable imports, data paths, network policy, private evaluation/security, sync snapshots, window/tray, updater configuration, CI, and Trellis adapters/tests.
- No live provider request, real user data operation, native WebView interaction, installer/signing, hosted GitHub job, or five fresh authenticated harness sessions ran.
- Service probes are additional evidence, not replacements for existing gates. Unreported code is not certified defect-free.

## Tests and audit results

| Check | Current result | Receipt |
| --- | --- | --- |
| just ci | FAIL; frontend build passed; Vitest 486 passed / 1 failed, 64 files; Rust recipes were not reached by the aggregate command | evidence/just-ci.log and result JSON |
| just fmt-check | PASS | evidence/fmt-check.log |
| just clippy | PASS | evidence/clippy.log |
| just test-rust | PASS; 550 passed, 0 failed, 1 ignored live-provider test | evidence/test-rust.log |
| Python harness suite | FAIL; 19 test methods, 5 failure entries across 4 failing methods; 4 entries concern adapter defects, 1 obsolete assertion | evidence/harness-python-tests-first.txt |
| Five platforms x three emitted phase steps | 15/15 content checks passed | evidence/harness-phase-summary.json |
| Date tests in UTC / America/Chicago / Asia/Shanghai | PASS / FAIL / PASS | evidence/dates-*.log and result JSON |
| npm audit | 7 affected development packages: 3 high, 3 moderate, 1 low | evidence/npm-audit.json and parsed summary |
| cargo audit | 6 affected package/advisory pairs: rustls, two quick-xml versions, quinn-proto; separate informational warnings | evidence/cargo-audit.json and parsed summary |
| actionlint | PASS; static only | evidence/actionlint.log |
| Synthetic compiled-service probe | Reproduced both targeted defects; probe exit 0 asserts the old failures | evidence/product-probe-run.log |
| git diff --check | PASS on tracked diff; final task-artifact checks are separate | evidence/artifact-validation.json |

Full command details and dependencies: [gate analysis](gate-analysis.md). Counts preserve their measurement units: affected package reports are not proven application exploits; Python failure entries are not distinct test methods. The npm raw receipt includes CLI notices, so the derived summary is the structured JSON artifact.

## Prioritized findings and root causes

| Priority / task | Finding and responsible source | Proposed change | Mandatory acceptance |
| --- | --- | --- | --- |
| P1 / T01 | cli_adapter.py:468-474 appends mode flags regardless of explicit False; :553-554 returns grok -c and drops session ID | Honor launch opt-out; reconcile current native true/default policy; preserve named resume | Focused adapter tests, two resume IDs, no resume API expansion, unchanged other platforms; aggregate Python suite after T06 |
| P1 / T02 | dates.ts:17 parses a date label as an instant before fallback; dates.test.ts:23 fails west of UTC | Recognize calendar-only labels first; retain host-local instant conversion | Three timezone processes, midnight/offset/DST cases, just build and just test |
| P1 / T03 | Locked dependency versions trigger current public advisories; main gate does not detect them | Minimal compatible dependency updates plus reachability/warning dispositions | Both audits, supported Node22/Rust1.88 just ci, affected network/security behavior |
| P1 / T04 | portable.rs:1045 commits before :1048 installs media | Stage/install before database commit, track and clean new media, preserve original errors | Ancestor-file collision, later/partial install, commit and cleanup failures; Rust gate; isolated native smoke later |
| P1 / T05 | lib.rs:42-48 always uses default resolver; data_path.rs:81-88 never consumes configured selection | Stable bootstrap pointer and selected data directory, plus reviewed safe migration handoff | Repeated synthetic restarts, WAL snapshot, accepted-write drain, mutation rejection, failure recovery; final native restart later |
| P2 / T06 | Guide still describes beta.3, skills-only Kimi and old marker/permission/model claims | Refresh current native contracts and role-isolated context; replace obsolete literal marker test | Five canonical/alias outputs, imports/links, full Python suite; current/historical evidence separated |
| P2 / T07 | justfile:136 and CI omit harness/instruction/security checks | Required deterministic harness gate and independent weekly/manual advisory workflow definitions | Negative structural fixture, full gates, actionlint, explicit failure propagation |
| P2 / T08 | Version drift, broken PATH Codex launcher, exact supported tools and fresh sessions unverified | Concrete isolated setup and native/session plan with separate execution approval | Selected binary/version receipts, clean reconstruction, five fresh native sessions, isolated product acceptance |

### Reproduced data defects

Portable import: a valid bundle references blocked/image.png while the target media root contains a file named blocked. The API returns IO; prompt count changes from 0 to 1; media is absent. Pre-existing media-conflict tests stop before a transaction, so they do not exercise the failing post-commit path.

Data path: applyChange reports restartRequired=true for a synthetic selected directory. Running the resolver used by startup still returns fake-app-base/data and reports a pending restart. Existing tests assert copied files/config but never consume that config on a subsequent startup.

The data-path repair must also protect live SQLite handoff. Current raw-copy migration and open writers create a risk once target adoption works; concurrent corruption/loss was not reproduced in this audit. T05 must complete its write-path inventory and strong handoff design before implementation. A resolver-only repair is not approved by this plan.

Detailed source chains, regression gaps and probe reproduction: [product audit](product-audit.md).

## Instruction alignment and harness capability boundaries

Root/shared application rules have one source. Root, src and src-tauri CLAUDE.md files import their sibling AGENTS.md. No conflicting application rule was found in that chain. Missing root CONTEXT.md is not a request to create one.

The five-harness guide is incomplete for the current environment:

- Project Trellis is 0.7.0-beta.4; PATH CLI is 0.6.17; the guide's matching beta.3 baseline is historical.
- The marker renderer now supports canonical-ID aliases. One test still prohibits valid product-name markers.
- Current Kimi adapters contain custom agents. Generated meta guidance still describes no agent directory. Record the contradiction in tracked guidance; do not hand-patch one ignored copy.
- Grok help advertises --always-approve and --resume, not --yolo. Kimi2.0 --yolo and --auto have distinct approval semantics.
- OMP implement/research roles pin an alias; check does not. An alias is not evidence of actual model or cost.
- The universal context fallback conflicts with the current Codex research-role isolation. Research and implementation/check loading must be separate.
- The PATH Codex npm launcher cannot find its Windows optional package. Explicit desktop Codex0.159.2 succeeds. The reason the optional package is absent remains unknown.

| Harness | Appropriate strong-model planning/review | Bounded cheaper execution | Evidence boundary |
| --- | --- | --- | --- |
| Claude Code | Rule/import consistency, cross-layer review, independent transaction and permission review | Approved fixtures, small patches, documentation through a verified model selection | Hook registration and role files were inspected. A self-fixing trellis-check role needs explicit read-only authority for audit. |
| Codex | Source tracing, regression diagnosis, contract review, command evidence | Exact owned-file tasks via verified model settings | Desktop binary works. Current danger-full-access/never is not a read-only OS sandbox; audit restrictions were instructions. |
| Grok Build | Explicit-context plan/explore review and source mapping | Shell-capable role for approved scripts/tests; session model selection | Inspect shows rules/three agents and nine disabled Claude-compatible hooks. Use pull context. Live roles/resume/permissions unverified. |
| Kimi Code | Current custom-agent/context and approval-policy review | Fixed fixtures/docs/patches with current session model selection | CLI2.0/custom-agent files observed; native invocation/model inheritance unverified. Never promote --yolo to --auto implicitly. |
| OMP | Strong plan/review through verified role configuration | Approved bounded task role and resolved lower-cost model | Model alias and credential fallback must be checked. Do not enable --plan-yolo under the requested manual approval workflow. |

Current observed controls, exact CLI versions, source anchors and recommendation limits: [harness audit](harness-audit.md). These are task-assignment recommendations, not a benchmark or pricing ranking. No cheaper-model implementation occurred during this audit.

Official Codex subagent documentation was searched and fetched on 2026-09-30. It states that omitted role model/reasoning/sandbox values inherit, and that live parent permission overrides are reapplied to children. The local role TOML alone therefore does not establish an enforced sandbox. Primary page: https://developers.openai.com/codex/subagents. Local evidence remains the authority for which installed entrypoint actually works.

## Approved-work writeback proposal

Use project-owned documentation and specifications as the durable target. Shared application contracts apply to all five harnesses. Native command/context/permission/model controls carry a specific tool/version label. Update the relevant Dashboard, portable-import and data-path specifications after their tests pass. T06 owns the five-harness guide and instruction alignment; T07 updates published gates. Global skills, external Trellis templates and Basic Memory are not changed by this plan.

## Plan and approval boundary

[Parent requirements](../prd.md), [architecture decisions](../design.md), and [execution order / child links](../implement.md) are complete as planning artifacts. All eight children contain requirements, design, required checks and curated context.

The proposed order is T01/T02, T03/T04, T05 design gate and approved repair, T06 baseline guidance, T07 integration, then separately approved T08 acceptance. T08 supported-toolchain preparation can be planned earlier when required by T03. T06 appends later evidence after T08; there is no circular completion dependency.

T05 proposes that the selected path remains the SQLite data directory and that successful migration enters a read-only pending-restart interval. Moving sibling media/rule/backup/log roots, changing schema/wire contracts, or broadening the mutation seam requires a revised plan. T08 setup changes and authenticated/native sessions need an exact additional approval. No implementation, commit, archive or publication is implied by creating these tasks.

Independent initial plan reviews are preserved in product-plan-review.md and harness-plan-review.md. Their follow-up dispositions distinguish corrected planning contradictions from intentionally open execution gates.
