# Research: Five-harness workflow audit

- Query: Audit Claude Code, Codex, Grok Build, Kimi Code, and OMP instruction discovery, permissions, model routing, task context, and review boundaries. Diagnose existing workflow tests and propose approval-gated repairs.
- Scope: Local repository, ignored project adapters, installed CLI help and package source. Read-only outside this task's research directory.
- Date: 2026-09-30 (America/Chicago).
- Task: `.trellis/research/archive/2026-09/09-30-evergreen-five-harness-audit`; planning only.

## Findings

### Current result

The Python suite ran 19 test methods and reported five failure entries. Four entries expose two current adapter defects: Grok and Kimi ignore `skip_permissions=False`, and Grok drops the requested resume ID. The fifth entry is an obsolete marker-spelling assertion. The renderer now maps canonical IDs to product labels, and all 15 direct phase-output checks retain their expected content. Do not restore the former marker patch to make the obsolete test pass.

The durable five-harness guide describes the 2026-09-07 baseline. Several statements conflict with the current project and installed tools. The application instruction entrypoints remain aligned: the root and nested `CLAUDE.md` files import their sibling `AGENTS.md`; the root adds a loading note. No application-rule conflict was found in those entrypoints.

The required `just ci` recipe does not run the Python workflow tests. A successful product gate therefore cannot establish harness workflow health.

### Evidence inventory

All paths in the following table are relative to this `research/` directory. Receipts retain current output. They do not replace the older evidence described in the project guide.

| Evidence | Command or inspection | Result and boundary |
| --- | --- | --- |
| `evidence/harness-python-tests-first.txt` | `python -B -X utf8 -m unittest discover -s .trellis/scripts/tests -p test_*.py` | Exit 1; 19 test methods; five failure entries. First failure retained. No agent command was executed by these argv tests. |
| `evidence/harness-phase-output.txt`, `harness-phase-summary.json` | `python -B -X utf8 .trellis/scripts/get_context.py --mode phase --step <1.3,2.1,2.2> --platform <claude,codex,grok,kimi,omp>` | 15 invocations; all exit 0. Step 1.3 retains manifest curation. Steps 2.1 and 2.2 retain dispatch and `Active task:` guards. Static emitted-text evidence. |
| `evidence/harness-versions.txt` | Project `.trellis/.version`, `Get-Command`, six CLI `--version` calls | Version mismatch and PATH Codex launcher failure reproduced. |
| `evidence/harness-{claude,grok,kimi,omp,trellis}-help.txt` | Five installed CLI `--help` calls | All exit 0. Parser/help evidence; no model calls. |
| `evidence/harness-trellis-init-help.txt` | `trellis init --help` | Five flags and `--skip-existing` are advertised. No init or update ran. |
| `evidence/harness-grok-inspect-help.txt`, `harness-grok-inspect.json` | `grok inspect --help`; `grok inspect --json` | Current project rules and three Trellis agents discovered. All nine project Claude-compatible hooks disabled. `projectTrusted=true` is local discovery only. The JSON retains selected discovery fields and omits unrelated MCP and user hook configuration. |
| `evidence/harness-codex-launcher-diagnosis.txt`, `harness-binary-locations.txt` | Command resolution and installed package source | npm launcher lacks the required Windows optional package and fallback executable. No repair ran. |
| `evidence/harness-codex-bundled-version.txt`, `harness-codex-bundled-help.txt` | Explicit desktop-bundled `codex.exe --version` / `--help` | Both exit 0; bundled binary reports `codex-cli 0.159.2`. The desktop binary and failing PATH launcher are distinct entrypoints. |
| `evidence/harness-adapter-sources.txt`, `harness-tracked-sources.txt` | Line-numbered current project source excerpts | Preserves ignored adapter and tracked contract evidence. |
| `evidence/harness-omp-model-source.txt` | Installed OMP task executor source | Override/frontmatter input, configured resolution, and credential fallback are visible. No model was selected or called. |

### Version and launcher baseline

| Component | Observed on 2026-09-30 | Interpretation |
| --- | --- | --- |
| Project Trellis | `.trellis/.version`: `0.7.0-beta.4` | Current project artifact version. |
| PATH Trellis CLI | `0.6.17` | CLI warns that it is older than the project. Existing reconstruction instructions cannot be replayed with an assumed matching CLI. |
| Claude Code | `2.1.284` | `--version` and `--help` pass. |
| Codex PATH npm package | `0.159.2`; `--version` fails | `@openai/codex-win32-x64` is missing. The launcher fallback executable is also absent. |
| Codex desktop-bundled executable | `codex-cli 0.159.2` | Explicit binary invocation succeeds; do not report that the whole Codex app is broken. |
| Grok Build | `1.0.45 (c33bff361a6f) [alpha]` | Current help and inspect receipts available. |
| Kimi Code | `2.0.0` | Current CLI semantics differ from the guide's 0.41.0 baseline. |
| OMP | `18.4.4` | Current help exposes role-specific model controls and automatic plan transitions. |

The Codex PATH source is `C:/home/lyh/.npm-global/codex.ps1`. It calls `C:/home/lyh/.npm-global/node_modules/@openai/codex/bin/codex.js`. Lines 79-109 resolve the platform package, then the vendor fallback, and throw when neither contains the executable. The installed package declares the Windows optional dependency, but the directory is absent. The cause of that package's absence is not established. The working desktop binary was found by `Get-Command codex -All`; no PATH or install change was made.

### H1 — P1: Permission opt-out is ignored

- Evidence: `.trellis/scripts/common/cli_adapter.py:387` defines `skip_permissions=True`; lines 468-474 always construct Grok and Kimi argv with `--yolo`. The flag does not depend on the caller's explicit `False`.
- Reproduction: `test_cli_adapter.py:63-67` fails for both platforms. The returned arrays are `['grok', '-p', 'audit-only-construction', '--yolo']` and the corresponding Kimi array, despite `skip_permissions=False`.
- Root cause: unconditional platform-specific argv lists. The tested code path does not read the opt-out value.
- Impact: callers requesting normal permission handling receive a mode-changing flag. Grok's acceptance of the token is unresolved; Kimi 2.0.0 defines the token as Ask When Needed, which automatically permits routine actions.
- Contract issue to resolve before implementation: `grok --help` advertises `--always-approve` and `--permission-mode`, but no `--yolo`. Kimi 2.0.0 distinguishes `--yolo` (Ask When Needed) from `--auto` (Never Ask). The shared Boolean name cannot establish equivalent native behavior by itself.
- Proposed repair: preserve the explicit false path; select and document the intended true-path policy separately for each harness. Update docs and argv tests together. Do not keep the historical Grok `--yolo` assertion merely to preserve a former test. Do not broaden other platforms or change the default without a separately approved contract decision.
- Acceptance: false-path arrays contain no automatic-approval token; true/default arrays match the approved native policy; unrelated platform snapshots remain unchanged. Run the full Python suite. A parser/help or unit PASS must remain separate from any later live approval-mode acceptance.

### H2 — P2: Grok named resume loses its target

- Evidence: `.trellis/scripts/common/cli_adapter.py:553-554` returns `['grok', '-c']`. The method takes `session_id` at line 500.
- Reproduction: both named-ID tests fail at `test_cli_adapter.py:88-97`.
- Native contract: current Grok help lines 29-30 define `--continue` as the most recent session for the working directory. Lines 114-115 advertise `--resume [SESSION_ID_OR_TITLE]`.
- Root cause: the Grok branch ignores `session_id`. A requested session can be replaced by the most recent session.
- Proposed repair: construct the approved named resume form with the exact ID and retain tests with two different IDs. Test array construction only during implementation unless a separate session-resume test is authorized.

### H3 — P2: Marker assertion no longer matches the renderer contract

- Evidence: `test_workflow_phase.py:162-173` prohibits `Claude Code`, `Kimi Code`, and `Oh My Pi` in marker lists. Current `.trellis/workflow.md` uses those labels.
- Root cause: `.trellis/scripts/common/workflow_phase.py:145-183` now maps `claude`, `kimi`, and `omp` to those labels through `_PLATFORM_MARKER_LABELS`. The test enforces the older workaround instead of the current public rendering path.
- Counter-evidence against a runtime regression: all existing phase-content tests pass, and all 15 actual CLI phase extractions succeed with meaningful content. Claude/OMP retain the hook-injection block; Grok/Kimi retain the pull-based block; Codex retains its namespaced dispatch path.
- Proposed repair: replace the spelling prohibition with canonical-ID-to-label behavior assertions at `resolve_effective_platform` plus `filter_platform`, retain marker-balance checks, and retain the raw-filter heading-only regression as an intentional test of the lower-level API. Preserve auto/inline Codex assertions.
- Acceptance: demonstrate correct output for all five canonical IDs, dispatch/manifest/task guards, both Codex modes, and balanced markers. Do not rewrite working marker lists to satisfy the obsolete assertion.

### H4 — P2: Product gates omit failing workflow tests

- Evidence: `justfile:135-136` defines `ci: build test fmt-check clippy test-rust`. `.github/workflows/ci.yml:46-47` invokes that recipe. Neither path runs `.trellis/scripts/tests`.
- Root cause: the local regression suite is outside the published required gate. These failures can coexist with a successful product build and test suite.
- Proposed repair: add a named workflow-test recipe and include it in the agreed broad gate or a required CI job. Add the recipe to root verification guidance and `docs/harness-workflows.md`. Ensure the selected Python interpreter is available in that CI job.
- Acceptance: the original failing suite must cause the new gate to exit nonzero. After H1-H3 pass, run the complete broad gate. Do not edit test expectations just to obtain a green gate.

### H5 — P1/P2: Durable guidance is stale and reconstruction is not current

| Claim or omission | Current evidence | Required plan item |
| --- | --- | --- |
| Guide claims matching Trellis `0.7.0-beta.3` (`docs/harness-workflows.md:3-4,26-33`). | Project beta.4 and PATH CLI 0.6.17. | Record project, generator, and binary versions separately. Resolve the approved generator version before reconstruction. Do not silently run upgrade/update/init. |
| Guide forbids product-name markers (`:100-109`). | Current runtime has ID-to-label aliases. | Replace the old marker-patch prescription with the current resolver contract and behavioral tests. |
| Kimi is described as skills-only with no generated agents (`:79,122-141,208,228`). | `.kimi-code/agents/trellis-{implement,check,research}.md` exist; matching role skills now describe custom-agent dispatch. CLI 2.0.0 advertises Markdown `--agent-file`. | Document the observed agent route and mark native discovery/invocation as unverified. Do not carry forward the old absolute denial or claim that existence alone proves native execution. |
| Shared Trellis meta platform map still says Kimi has no agent directory. | `.agents/skills/trellis-meta/references/platform-files/platform-map.md` conflicts with generated Kimi agent definitions. | Record the conflict in durable project docs; select a generator or documented project override as the future repair source. Avoid a one-file ignored patch. |
| Permission section promises false omits `--yolo` and requires retaining Grok `--yolo` (`:170-175`). | False fails; native Grok help does not list the token; Kimi has new distinct approval modes. | Make docs, native supported argv, and tests agree under H1. |
| OMP table says all local Trellis agents set `model: pi/task` (`:151`). | Implement and research set the field; `.omp/agents/trellis-check.md:1-6` does not. Installed task resolution also includes configured aliases and credential fallback. | Describe each role's actual settings, inherited settings, and resolved model evidence. No price claim from a role alias. |
| Historical verification table uses `REPRODUCED` (`:216-229`). | Several commands are now failed, changed, or not rerun. | Keep the dated historical record and add a separately dated current receipt table. Do not promote old init/worktree evidence into current acceptance. |
| Universal fallback tells every child to read implement/check manifests (`:82-95`). | Current Codex researcher is role-isolated and must not load either manifest (`.codex/agents/trellis-research.toml:18-30`). | Split fallback by research, implement, and check role. Give the dispatch task path priority; preserve the no-guess rule. |

Fresh-checkout reconstruction was not executed in this audit. The old detached-worktree result is historical. A future replay requires approval, a selected matching generator, a disposable location, preservation of the existing dirty tracked Trellis files, and inspection of emitted content. Successful file creation is not a five-session acceptance test.

### Five-harness capability and assignment matrix

The following assignments are recommendations based on the observed controls. They do not rank model quality or price. Choose a strong available model for contract decisions and independent review. Choose a cheaper model only after confirming the account's actual selectable model and price.

| Harness | Discovery and context observed | Planning and independent review | Bounded implementation after approval | Boundaries |
| --- | --- | --- | --- | --- |
| Claude Code | Root/nested `CLAUDE.md` import `AGENTS.md`; local settings register session and agent hooks. Role files provide a dispatch-path fallback. Local Trellis agents have tool lists and no model pin. | Strong model; explicit read-only reviewer tool allowlist and authority. Appropriate for rule consistency, instruction loading, and second review of H1/H3. | Use an approved per-agent/session model for finite argv/test/doc changes; keep independent strong review. | `trellis-check` has Write/Edit/Bash and self-fixes. Hook presence does not prove a fresh session loaded the context. |
| Codex | Shared `.agents/skills`; native TOML roles; `SubagentStart` registration; role-isolated research fallback. Current child received the native research marker. | Strong model for adapter contract and parser boundary review; preserve role scope. | Approved lower-cost model through native per-agent settings or supported dispatch override; retain owned files and explicit task path. | Current runtime is `danger-full-access`/`never`. The audit write restriction is an instruction boundary, not an OS-enforced sandbox. Failing PATH launcher is distinct from the working desktop binary. |
| Grok Build | `inspect` confirms root rules and three project agents; nine Claude-compatible project hooks remain disabled. Explicit pull is required. | Native explore/plan can support code mapping and design review. A shell-capable role must own command-based verification; this audit did not invoke live native plan/explore roles. | Use a shell-capable custom/general role with session `--model` and `--reasoning-effort`; do not infer a Claude-style model tier. | Help/inspect proves advertised parser and discovery surfaces only. No bypass or named-resume session was invoked. |
| Kimi Code | Current local custom-agent Markdown and duplicate role skills; CLI exposes `--agent`, `--agent-file`, `--model`, and `--plan`; pull context remains explicit. | Strong model for current-route validation and contract review; inspect the actual role tool set. | Session model selection is documented by current help. Bounded tests/docs or explicit approved patches can use a lower-cost selectable model. | Current evidence does not establish whether old claims about ignored Claude `model` frontmatter remain valid. Native role invocation and inheritance require future proof. `--yolo` and `--auto` have different meanings. |
| OMP | Extension and role files exist; extension handles session/turn context; implement/research have a model alias while check does not. | Strong plan/review model through verified model-role configuration. Keep plan approval explicit. | Current help exposes `--smol`, `--slow`, `--plan`, and `--prewalk`; use an approved bounded task model only after the user approves implementation. | Do not enable `--plan-yolo`: current help says it auto-approves a plan and begins implementation. Credential fallback can change the resolved model. No live extension or task acceptance was run. |

All five `trellis-check` definitions permit changes or require self-fixing. They are implementation-stage quality roles. An independent audit needs explicit read-only authority and a tool policy appropriate to that authority. Research roles can persist evidence, but their write scope must remain limited to the named task's research directory.

### Proposed child work packages

The coordinating agent owns task creation and final priorities. These packages are proposals, not implementation approval.

| Order / priority | Proposed package | Owned files | Required checks | Model and tool applicability |
| --- | --- | --- | --- | --- |
| 1 / P1 | Restore permission policy and named Grok resume contracts (H1/H2) | `.trellis/scripts/common/cli_adapter.py`; `.trellis/scripts/tests/test_cli_adapter.py`; relevant sections of `docs/harness-workflows.md` | Existing failing cases, approved native argv snapshots, true/false/default cases, two exact resume IDs, unchanged other-platform arrays; full Python suite after H3 | Strong Codex/Claude design and review. Cheaper shell-capable executor may apply the agreed small patch. Grok/Kimi are affected consumers. |
| 2 / P2 | Replace obsolete marker test; make workflow checks required (H3/H4) | `.trellis/scripts/tests/test_workflow_phase.py`; `justfile`; `.github/workflows/ci.yml` if a separate job/interpreter is needed; `AGENTS.md`; guide verification section | Five-ID behavioral outputs, auto/inline Codex, marker balance; demonstrate gate catches first-failure state; run required broad gate | Cheap executor after strong parser-contract review. Applies to all five harnesses. Working renderer and marker blocks should remain unchanged unless new evidence requires a repair. |
| 3 / P1 | Establish version and reconstruction policy (H5) | `docs/harness-workflows.md`; root navigation/verification guidance only where needed; approved tracked reconstruction support if chosen | Version preflight; selected CLI matches target artifact contract; disposable reconstruction and five entrypoint checks; retain modifications; no hidden force/update path | Strong planning, then bounded executor. External generator/global installation changes require a separately approved target. Applies to all five harnesses. |
| 4 / P2 | Refresh role routing and model/permission documentation (H5) | `docs/harness-workflows.md`; a selected project-owned guide or skill only if approved | Compare docs against current adapters, help, and emitted context; separate research fallback; verify self-fixing check warning; no account/price claims without proof | Cheap evidence-driven documentation executor with strong independent review. Name Claude, Codex, Grok, Kimi, and OMP applicability on each rule. |
| 5 / P2 | Record native acceptance and launcher preflight boundary | Guide and task evidence; no automatic machine-global edits | Separate five fresh-session hook/context/trust receipts; role write-scope check; selected model identity; shell capability; explicit-plan approval respected; current CLI launcher version check | Strong review. Live model or global Codex repair work is outside this read-only audit and needs an approved follow-up scope. |

Product behavior, schema, data path, credentials, global skills, and external knowledge stores are outside these packages unless the user approves an additional target. Durable project writeback should precede any optional team-knowledge capture.

## Files Found and Code Patterns

| File | Purpose / cited pattern |
| --- | --- |
| `AGENTS.md:30-47,58-85` | Shared application rules, nested rule loading, public verification gates, Runtime Bridge contract. |
| `CLAUDE.md:1-9`; `src/CLAUDE.md:1`; `src-tauri/CLAUDE.md:1` | Sibling imports; no duplicate application rule body. |
| `code_map.md:7-19,69-73` | Source navigation and ignored adapter routing. |
| `.trellis/workflow.md:486-573` | Phase 2 dispatch, role guards, context injection/pull paths, and self-fixing checks. |
| `.trellis/scripts/common/workflow_phase.py:135-202` | Platform normalization, ID-to-label map, Codex dispatch mode. |
| `.trellis/scripts/common/git_context.py:91-103` | Public phase CLI resolves aliases before filtering. |
| `.trellis/scripts/common/cli_adapter.py:382-410,464-474,549-558` | Agent argv contract, Grok/Kimi policy defect, native OMP refusal, named resume defect. |
| `.trellis/scripts/tests/test_cli_adapter.py:55-97` | First-failing permission and resume assertions. |
| `.trellis/scripts/tests/test_workflow_phase.py:54-138,159-207` | Correct public content tests, Codex modes, obsolete marker prohibition. |
| `.codex/config.toml:12-18,30-39` | Local comments on hook trust and explicit subagent recursion limit. Runtime acceptance remains separate. |
| `.codex/agents/trellis-research.toml:18-30`; `.codex/agents/trellis-check.toml:1-8,20-37` | Research context isolation versus workspace-write self-fixing checker. |
| `.claude/settings.json:5-87`; `.claude/agents/trellis-check.md:19-47` | Hook registrations, pull fallback, and Write/Edit self-fixing role. |
| `.grok/agents/trellis-check.md:9-27,48-76` | Required pull context, native dispatch name, writable checker. |
| `.kimi-code/agents/trellis-check.md:13-30,48-74`; `.kimi-code/skills/trellis-research/SKILL.md:23-26` | Current custom-agent route and explicit task path. |
| `.omp/agents/trellis-implement.md:5-6`; `.omp/agents/trellis-research.md:6-7`; `.omp/agents/trellis-check.md:1-6,23-29` | Per-role model-field difference and writable checker. |
| `.omp/extensions/trellis/index.ts:977-1009` | Turn/context event handlers; source presence alone is not runtime acceptance. |
| `justfile:135-136`; `.github/workflows/ci.yml:46-47` | Product CI omits the Python harness suite. |

## External References and Versions

Primary evidence for installed behavior is the exact local CLI help/version output and installed package source captured above. An official OpenAI subagents page was fetched by the coordinating agent during this audit: `https://developers.openai.com/codex/subagents`. The coordinator reported that omitted custom-role model/reasoning/sandbox values inherit and that live parent runtime approval/sandbox settings can supersede role defaults. The capability matrix therefore does not infer OS enforcement from the local TOML alone.

No live model availability, comparative pricing, fresh-machine trust, hidden Grok alias acceptance, Kimi model-frontmatter semantics, or full OMP task runtime was verified here. No unsupported historical claim is promoted to current fact.

## Related Specs

- Root `AGENTS.md`: durable instruction authority, Runtime Bridge boundary, verification and permission rules.
- `.trellis/workflow.md`: planning gate, role dispatch, check self-fix, and persistence contract.
- `.trellis/spec/guides/index.md`: verify reviewer claims against actual source and distinguish intentional design.
- `.trellis/spec/cross-layer/index.md`: domain invariants remain relevant to product work; this research makes no product changes.
- `docs/harness-workflows.md`: intended durable five-harness guide; several sections require the approved refresh described above.

## Caveats / Not Found

- No code, adapter, specification, skill, task lifecycle, trust, PATH, installation, or Git operation was performed by this researcher. Only this report and owned `research/evidence/harness-*` files were written.
- No model calls, bypass execution, live resume, real credentials, init/update/repair, native app launch, or fresh checkout reconstruction ran.
- The observed source explains the current permission/resume failures. The specific previous update or edit that introduced those regressions was not established. Existing dirty Trellis changes remain untouched.
- The current Codex research hook was present in this child prompt. That is one current-session observation, not a fresh-session result for all five harnesses.
- Grok inspect reports one `privacy` unknown-field warning. The source config and security effect were not investigated; do not invent an impact or make a global fix.
- No root `CONTEXT.md` exists in the inspected repository. Existing code maps were used. No substitute context file was created.
- The test suite has five failure entries across four failing test methods because the permission test has two failing subtests. Do not report 14 passed / 5 failed methods.
- The report records a stale Kimi claim in the shared generated meta skill. The approved source for a durable generator repair still needs to be selected by the coordinator/user; do not hand-edit an ignored skill as the only fix.
