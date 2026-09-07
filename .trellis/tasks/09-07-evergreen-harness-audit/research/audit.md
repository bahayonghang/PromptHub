# Evergreen project and five-harness audit

Date: 2026-09-07. Repository: PromptHub Desktop. Baseline: dev at f531ea7ec7cc67d175e1c985295fc3e62b291451.
Authority: audit, existing checks, and planning artifacts only. No implementation, task activation, real credentials, native UI operation, installations, commits, remote writes, or knowledge-base publication.

## Verdict

The existing application gate passes, but it does not cover several meaningful workflow failures.
Three harness phase routes demonstrably lose essential instructions; four application control-flow defects merit focused regression tests.
Project instructions agree on core application boundaries, but five-harness onboarding is not reproducible from tracked files alone.
No P0 incident or production credential leak was observed.

Evidence levels:
- REPRODUCED: command output or pure-function behavior observed in this audit.
- SOURCE-CONFIRMED: the faulty control flow is present; a new runtime regression has not been executed.
- HISTORICAL-FIXED: a real historical failure with a current correction.
- UNVERIFIED: no acceptance evidence, not a failed test.

## Structure and inspected boundaries

| Surface | Authority and inspected files | Assessment |
| --- | --- | --- |
| Application entry | code_map.md; src/main.tsx; src/App.tsx; src/store/appStore.ts | React bootstrap and readiness are distinct from native startup. |
| IPC | src/runtime/index.ts; src/features/evaluation/api.ts; src-tauri/src/lib.rs; src-tauri/src/commands | Runtime Bridge is the required frontend boundary; command envelopes and error codes are stable. |
| UI | src/components/ui/Modal.tsx; src/components/ui/Modal.test.tsx; src/features/evaluation/EvaluationWorkbench.tsx; components/MatrixSetupPanel.tsx | Real component coverage exists for Modal; editable evaluation JSON has an uncovered draft-state defect. |
| Business/storage | src-tauri/src/services/evaluation.rs; security.rs; ai.rs; network_safety.rs; src-tauri/src/state.rs; src-tauri/src/storage/mod.rs | Services are separable from Tauri. Crypto commits and redirect authorization need stronger invariants. |
| Verification | package.json; package-lock.json; vitest.config.ts; justfile; src-tauri/Cargo.toml; Cargo.lock; .github/workflows/ci.yml | Local gates are comprehensive at unit/property level. Toolchain minimum claims drifted. |
| Agent guidance | root/src/src-tauri AGENTS.md and CLAUDE.md; .trellis/workflow.md; .trellis/scripts/common/workflow_phase.py; cli_adapter.py; local five-tool directories | Canonical application rules are consistent; platform filtering and local-only delivery are not. |

This is a bounded risk audit, not exhaustive certification of every application feature.

## Executed checks and failure ledger

| Command / evidence | Result |
| --- | --- |
| just ci from repository root | PASS, exit 0: production frontend build, Vitest, Rust fmt-check, Clippy with warnings denied, Rust tests. Full local output: research/just-ci.log. |
| Vitest inside just ci | 57 files, 451 tests passed, zero failed. |
| Rust inside just ci | 481 library tests plus 41 integration/property tests passed: 522 passed total, zero failed. One live provider test ignored. Binary/doc targets contain zero tests. |
| Ignored live_openai_compatible_smoke | Requires explicit PROMPTHUB_LIVE_OPENAI_* environment variables. Intentionally not enabled. |
| security_properties | Four passed; rekey_preserves_access ran over 60 seconds; complete target 108.57 seconds. This was slow, not hung or failed. |
| get_context.py --mode phase --step 1.3/2.1/2.2 --platform claude/codex/grok/kimi/omp | 15 probes; 9 semantic failures (claude/kimi/omp at all three steps), despite all returning exit 0. Full output: research/phase-probes.json. |
| cargo metadata --offline --locked --manifest-path src-tauri/Cargo.toml --format-version 1 --filter-platform x86_64-pc-windows-msvc | PASS; selected dependency metadata includes Rust 1.88 requirements. Extract: research/rust-toolchain-evidence.json. Not a Rust 1.88 build. |
| CLI versions / discovery | Claude 2.1.263; Codex 0.153.4; Grok 1.0.22; Kimi 0.41.0; OMP 18.1.12; Trellis 0.7.0-beta.3. |
| Grok inspect --json | Project AGENTS/CLAUDE and three Grok agents discovered; nine Claude-compatible project hooks disabled. No model invoked. |
| claude plugin validate .claude/agents | PASS for frontmatter parsing only; not native session injection acceptance. |
| Pure CLIAdapter construction | skip_permissions=False still produces --yolo for Grok/Kimi; Grok named resume loses its session ID. No produced command was executed. Evidence: research/adapter-probes.json. |

Local environment: Node v26.7.0, Cargo 1.98.0, just 1.58.0. Installed dependencies were used; npm ci was not rerun and no dependency installation was performed.
Logs are ignored by the existing *.log rule; Markdown summaries and JSON evidence are reviewable planning artifacts.

### Historical CI root cause

Read-only gh run list returned seven runs: six success and one failure.
[Failure 33074617006](https://github.com/bahayonghang/PromptHub/actions/runs/33074617006), 2026-08-27, SHA 1f294a685c89207b4c341679d1913ed9202db031:
319 frontend tests passed, one failed at Modal.test.tsx:32. The test asserted focus after finding the DOM, while Modal.tsx:78 schedules focus in requestAnimationFrame.
DOM presence does not imply the frame callback has run. The frontend failure stopped later just ci recipes.
Commit 8f39e67a81b2dcab33cbed447de649eacd5ddd15 corrected the test; current src/components/ui/Modal.test.tsx:33 waits for focus.
Status: HISTORICAL-FIXED. Do not reopen the fix.

[Latest observed successful remote CI 33869036475](https://github.com/bahayonghang/PromptHub/actions/runs/33869036475) tested SHA 7b3bb9f8344c05681416fba2b3ee9fc3b33fe513, not current HEAD.
.github/workflows/ci.yml:3 documents PR-only execution for main/dev. No push-trigger, package/release, or native interaction evidence is implied.

## Prioritized findings and owning children

### F1 — P1 — Redirect credentials can be restored outside the original origin (SOURCE-CONFIRMED)

Evidence: src-tauri/src/services/network_safety.rs:115 ignores port; src-tauri/src/services/ai.rs:229 and src-tauri/src/services/evaluation.rs:790 replace authorization permission with the latest hop comparison.
Same host on a different port retains credentials. A-to-B drops Authorization, then B-to-B/path restores original credentials.
Existing evaluation.rs:2932 covers a single cross-host hop, not the multi-hop restoration.
Owner: 09-07-redirect-credential-boundary.
Mechanism: compare scheme, host, effective port; authorization eligibility only narrows across the entire chain. Preserve independent SSRF checks.
No production leak was observed and no real credentials were used.

### F2 — P1 — In-flight private run can commit ciphertext under a retired key (SOURCE-CONFIRMED)

Evidence: evaluation.rs:1001 captures seal_key, awaits provider at :1041, encrypts result with that old key at :1056.
security.rs:426 rotates the DEK and rekeys rows, then publishes the new cache at :442.
A completed password rotation during provider execution leaves existing run input under the new key and later output under the old key.
Owner: 09-07-evaluation-rekey-consistency.
Mechanism: short serialized key-plus-DB mutation boundaries for private run insert/finalization and rotation, using the existing encryption mutex. No lock spans provider await.
A second unguarded read of the key is insufficient. Proposed lock-at-completion semantics are explicit in the child design and need plan approval.
No runtime reproduction was added in this audit.

### F3 — P1 — Three harness phase routes silently omit instructions (REPRODUCED)

Evidence: .trellis/scripts/common/workflow_phase.py:136 matches normalized spellings only.
.trellis/workflow.md:383 and :475 use display names; actual callers use claude/omp/kimi:
.claude/commands/trellis/continue.md:47, .omp/commands/trellis-continue.md:49, .kimi-code/skills/trellis-start/SKILL.md:48.
The 1.3 and 2.1 outputs contain just the heading; 2.2 retains generic text without review delegation/context rules.
Owner: 09-07-harness-phase-context.
Mechanism: use canonical IDs in opening and closing workflow platform markers, retaining readable display names in prose. No new alias table or rule engine.

### F4 — P1 — Five-tool project setup is not reproducible from tracked artifacts (REPRODUCED inventory)

.gitignore:65-71 ignores all six relevant local directories (.agents plus the five platform directories).
Root AGENTS.md:30 describes Claude/Codex discovery but omits the other three; both READMEs omit a five-tool recovery route.
Local adapters exist, which is different from an installable project contract.
Owner: 09-07-five-harness-guidance.
Keep local generated directories ignored. Add one tracked guide plus canonical routing links and a version-scoped setup procedure.
Candidate CLI, confirmed by help but NOT executed: trellis init --claude --codex --grok --kimi --omp --skip-existing.
Installed/project Trellis is 0.7.0-beta.3. --skip-existing does not repair existing drift.
Grok pull-context behavior and Kimi native custom-agent support must be documented accurately.

### F5 — P2 — JSON test inputs reject normal intermediate edits (SOURCE-CONFIRMED)

MatrixSetupPanel.tsx:157 renders JSON.stringify(testCase.inputs); :160 accepts only fully parsed objects; :173 discards incomplete text.
Typing a quote into {} temporarily invalidates JSON, so the controlled value resets.
Owner: 09-07-evaluation-input-drafts.
Store raw drafts at the owning workbench, keep incomplete input visible, parse and normalize at save, and block invalid submissions. Keep existing string conversion semantics.

### F6 — P2 — Cancelling the final matrix cell can leave parent success (SOURCE-CONFIRMED)

evaluation.rs:1319 checks cancellation before each cell; :1425 can persist a cancelled child; :1463 unconditionally marks the parent success after the loop.
A single-cell matrix cancelled during provider execution has no next iteration to take the cancellation branch.
Existing test at :2682 uses two cells and does not establish final-cell cancellation correctness.
Owner: 09-07-matrix-cancel-terminal.
Derive the final parent state from cancellation/terminal cell state before committing completion. Preserve existing meaning of completed/failed counters.

### F7 — P2 — Toolchain minimum and verification claims have drifted (REPRODUCED metadata; minimum build UNVERIFIED)

README.md:96-97 and README.en.md:96-97 claim Node >=18 and Rust >=1.77.2.
package-lock.json:4346 requires Node ^20 || ^22 || >=24 for locked Vitest.
src-tauri/Cargo.toml:7 and src-tauri/AGENTS.md:8 still claim Rust 1.77.2; the selected Windows dependency graph includes Rust 1.88 requirements.
Owner: 09-07-toolchain-ci-contract.
Align manifests, docs, and CI around explicit supported toolchains; run the claimed minimum in isolated CI before calling it verified.
Keep PR-only triggers unless separately approved; do not manufacture a CI failure for direct pushes.

### F8 — P2 — Dormant adapter ignores permission and session parameters (REPRODUCED pure function; live reachability UNVERIFIED)

.trellis/scripts/common/cli_adapter.py:454 and :458 append --yolo even when skip_permissions=False.
At :534 Grok resume returns grok -c, dropping the requested ID. Installed help distinguishes --continue from --resume <ID>.
No caller was found in the repository scripts; this is not evidence of an actual unapproved model execution.
Owner: 09-07-harness-adapter-arguments; lower scheduling priority than active phase recovery.
Honor the existing boolean and pass the exact ID to --resume. Validate argument arrays without launching models.

## Five-harness capability and responsibility matrix

Harness is the execution environment; model capability and price are separate choices.
Assignments below are engineering recommendations based on controllable interfaces, not benchmark rankings or measured cost savings.

| Harness | Native boundary and local route | Strong-model planning/review | Bounded cheaper-model execution |
| --- | --- | --- | --- |
| Claude Code | CLAUDE sibling imports; native independent subagents and per-agent model/tool controls; local hook injection plus child pull fallback. Phase route currently broken. | Security invariants, product/UX semantics, independent read-only review. | Documentation, regression fixtures, approved small UI changes; model can be selected per agent. |
| Codex | AGENTS hierarchy; .agents skills; native TOML roles with model/reasoning/sandbox settings; hooks need profile trust; current session supports delegated review. | Rust/TS cross-boundary diagnosis, lock-order review, original-command verification. | Narrow patches and test cases under a reviewed contract using an available lower-cost model profile. |
| Grok Build | Native agents, plan/explore, hooks and inspect; local inspection discovers project rules/agents but Claude-compatible project hooks are disabled. Use explicit pull context. Passive hook stdout is not Claude additionalContext. | Independent second opinion, source exploration. Native plan/explore lack shell, so route test execution to an authorized shell-capable role. | Small explicit task packages after confirmed model selection; do not assume a Claude-style model tier works identically. |
| Kimi Code | Current Trellis uses built-in coder/explore plus role skills. Native custom agents now exist; local skills' absolute denial is stale. Claude model frontmatter is ignored by Kimi. | Explicit task-package planning and review; plan mode has no shell. | A lower-cost session/model only when actually selectable; coder executes tests. Never claim inherited Claude model settings reduce cost. |
| OMP (Oh My Pi) | Extension-based context; native task agents and multi-provider model routing. Override/frontmatter/parent precedence, not assumed per-call model parameter. Phase route broken. | Strong planning and independent provider second opinion after route repair. | Good fit for mixed-provider delegation with verified role overrides; same tests and ownership contracts apply. |

Local versions and discovered files do not verify a fresh native session, hook trust, permissions, isolation, or provider billing.
The existing trellis-check role self-fixes during implementation; it must not be used as an unconstrained read-only audit role.
All audits in this turn were delegated with explicit read-only authority.

## Durable knowledge and applicability

After approval and successful checks:
- AGENTS.md remains canonical for project behavior; root/src/src-tauri CLAUDE.md import their sibling and do not duplicate rules.
- docs/harness-workflows.md (new, all five tools) owns startup/recovery, source/installed-version distinction, phase IDs, model routing, authority, and evidence boundaries.
- .trellis/spec/cross-layer/prompt-evaluation-loop.md records approved redirect/private-run/cancellation invariants; .trellis/spec/frontend/state-management.md records draft-versus-domain state.
- .trellis/workflow.md owns the actual phase markers. Record the local template delta in the harness guide because Trellis updates can overwrite managed content.
- For Kimi generated skills, use a version-scoped project correction now; changing an external generator/skill library is a separately selected target, not implicit permission.
- Basic Memory publication is deferred until approved outcomes exist. The project docs/specs satisfy this plan's durable-writeback requirement without changing a global skill library or team vault in this turn.

## Out of scope and evidence limits

No native WebView, installer, signing/update service, real AI provider, live sync/backup, data-path change, or schema mutation was exercised.
The updater pubkey remains a placeholder in src-tauri/tauri.conf.json:49; passing unit tests is not signing acceptance.
No five-model comparative benchmark or pricing measurement was run. Lower-cost means a verified cheaper selectable model in the relevant account, with the same acceptance gates.
No compatibility layer, old-data migration, generic validation engine, new dependency, or entire tooling-directory tracking is proposed.

## Primary capability sources

Retrieved 2026-09-07; implementations and installed versions remain separate evidence.

- [Claude Code subagents](https://code.claude.com/docs/en/sub-agents)
- [Codex instructions](https://learn.chatgpt.com/docs/agent-configuration/agents-md)
- [Codex subagents](https://learn.chatgpt.com/docs/agent-configuration/subagents)
- [Codex hooks](https://learn.chatgpt.com/docs/hooks)
- [Grok subagents](https://docs.x.ai/build/features/subagents)
- [Grok hooks](https://docs.x.ai/build/features/hooks)
- [Grok instructions and skills](https://docs.x.ai/build/features/skills-plugins-marketplaces)
- [Grok CLI/inspect](https://docs.x.ai/build/overview)
- [Kimi custom agents and model-field limitations](https://www.kimi.com/code/docs/en/kimi-code-cli/customization/agents.html)
- [Kimi hooks](https://www.kimi.com/code/docs/en/kimi-code-cli/customization/hooks.html)
- [OMP task agent discovery/model routing](https://github.com/can1357/oh-my-pi/blob/main/docs/task-agent-discovery.md)
- [OMP task wire schema](https://github.com/can1357/oh-my-pi/blob/main/docs/tools/task.md)
