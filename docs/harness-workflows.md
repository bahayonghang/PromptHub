# Five-harness project workflows

This repository uses mini-trellis for project memory. Start at
[the knowledge catalog](../.trellis/index.md). The managed assets are listed
in `.trellis/.mini-trellis-manifest.json`. Work assignments and permissions
come from the live session.

## Shared authority and reconstruction

Applicability: Claude Code, Codex, Grok Build, Kimi Code, and Oh My Pi (OMP).
`AGENTS.md` owns application rules. The root, `native/` and `crates/` each
require an `AGENTS.md` and a `CLAUDE.md` that imports it.
Only the root import file may add a loading note. Read the scoped rules before
editing a layer, including `crates/AGENTS.md` for the shared core and helper.

Generated `.claude/`, `.codex/`, `.grok/`, `.kimi-code/`, `.omp/`, and `.agents/`
trees are gitignored. Durable rules belong here or in `.trellis/spec/`.
The role routes below preserve the dated 2026-09-30 local-adapter observations.
For `mini-trellis` host wiring checks and asset refreshes, use
`mini-trellis doctor` and `mini-trellis refresh --dry-run` before modifying
generated adapter files. Do not hand-edit one ignored adapter as the only
repair. An external generator or a global skill change needs its own selected
target and authorization.

## Entrypoints and context routes

| Harness | Entry point | Context boundary |
| --- | --- | --- |
| Claude Code | Root `CLAUDE.md`, then nested imports when files are read | Check whether hooks ran before relying on injected context. |
| Codex | `AGENTS.md` from the root to the working directory | Read deeper instructions explicitly. Trust and hook approval are local. |
| Grok Build | The audit found both instruction names and three local roles | Nine project hooks were disabled. Inspect the current session before relying on hooks. |
| Kimi Code | Local agent definitions and matching role skills | File presence does not prove native discovery or invocation. |
| OMP | Local agent definitions, commands and extensions | Use injected context only when the extension is active. |

Give each worker the assignment, allowed paths, relevant specs and verification
authority. If injection is incomplete, read the supplied source or ask the
coordinator for the missing scope. Do not infer a task path from a different
session. Keep research separate from implementation and do not recursively
dispatch the same role. The memory layer does not create tasks or supply task
manifests.

## Workflow renderer contract

The packaged `.trellis/scripts/common/workflow_phase.py` helpers can render
platform-specific sections from a supplied document. Resolve the platform with
`resolve_effective_platform` before calling `filter_platform`. A short ID such
as `omp` does not match a display marker such as `Oh My Pi` on its own.
Codex auto and explicit inline dispatch select different blocks.

`.trellis/scripts/tests/test_workflow_phase.py` supplies its own workflow
fixtures. It checks meaningful step content and missing-input errors without
depending on any machine's workflow file.

## Kimi generator conflict

Applicability: observed local beta.4 adapters and Kimi Code 2.0.0. These ignored
adapter definitions are separate from the committed beta.3 scaffold.
The audit found custom-agent Markdown and role skills even though the local
generator reference described a skills-only route. Native acceptance remains
**UNVERIFIED**. Repairing the external generator is separate scope. An ignored
edit would not make the correction reproducible.
Kimi uses session `-m/--model`; do not infer model selection from Claude YAML.

## Model selection and work assignment

| Harness | Observed selector and limit | Appropriate planning/review use |
| --- | --- | --- |
| Claude Code | Optional agent frontmatter model; local roles set tools and omit model. | Cross-layer planning/review with explicit read/write authority. |
| Codex | Optional role TOML model/reasoning fields; local values are commented. Omitted values inherit. | Source, tests, transactions, CI and independent review with explicit scope. |
| Grok Build | Session `-m/--model`; do not assume Claude model tiers. Current native plan/explore shell access is unverified in this audit. | Contract planning/review; use a role with verified shell access for tests. |
| Kimi Code | Session `-m/--model`; current custom-role route needs native verification. | Explicit-context work after native discovery is verified. |
| OMP | Implement/research declare `model: pi/task`; check omits model. Session selectors include `--smol`, `--slow`, and `--plan`. Resolution includes configuration and credential fallback. | Role work after resolved model and context are observed. |

A harness is not a price tier. Verify the selectable account model and current
price before assigning cheaper execution. Aliases and fallback do not prove
price or the actual model. Strong models own permission contracts, dependency
reachability/exceptions, SQLite/filesystem rollback, migration design and final
review. Bounded calendar fixtures, approved text, exact package-list execution
and CI wiring may use a verified cheaper model after inputs and checks are fixed.
No comparative model or billing trial is implied.

The 2026-09-07 guide described Grok plan/explore as lacking shell access. The
current help and inspect receipts do not enumerate those built-in role tools.
Keep that older statement historical until a current native-role inspection
establishes the capability.

## Permissions and launch arguments (historical)

The table records the 2026-09-30 adapter's argument mapping, not a current
launcher. Running a harness with changed permissions requires explicit approval.

| Harness/action | False | True or omitted default |
| --- | --- | --- |
| Grok launch (1.0.45) | No approval-mode flag | `--always-approve` |
| Kimi launch (2.0.0) | No mode flag | `--yolo` (Ask When Needed) |

Grok help has no `--yolo`. Kimi `--auto` means Never Ask and must not replace
`--yolo`. The shared Boolean does not imply equivalent native permissions.
Grok named resume uses `--resume <exact session_id>` with no approval flag;
`--continue` selects the most recent session. Kimi resume keeps
`--session <session_id>`. The audit recorded native `task` dispatch for OMP
and `--dangerously-skip-permissions` on the Claude true path.

OMP 18.4.4 exposes `--approval-mode=always-ask|write|yolo` and `--auto-approve`.
Select permission changes only within an approved native scenario. Its
`--plan-yolo` flag auto-approves the plan on the first resolve call and begins
implementation with `--plan-yolo-into` (default: the `smol` role). Do not enable
that flag when the user requires manual plan approval. The recorded help proves
advertised controls; no native approval-mode execution was performed.

Codex role TOML includes `sandbox_mode = "workspace-write"`, but effective
permissions depend on the live parent. The official subagent contract allows
inheritance and reapplies parent permission overrides. The audited session had
`danger-full-access` and `never`: scope restrictions were instructions, not
filesystem enforcement. Local TOML is not proof of a sandbox boundary.
Generated hook guidance requires user-level hooks configuration and one-time
approval; fresh-session acceptance remains unverified.

## Review authority

The audited `trellis-check` roles could inspect and self-fix. Independent read-only
review needs explicit read-only dispatch authority. A task or a question is not
implementation approval. Apply explicit approval only to agreed files and
behavior; changed shared contracts reopen review.

## Dated evidence and limitations

The 2026-09-30 audit receipts are archived under
`.trellis/research/archive/2026-09/09-30-evergreen-five-harness-audit/research/evidence/`.
Legacy implementation receipts live in each archived topic's `legacy/execution/`.

| Check | Observed result | Boundary |
| --- | --- | --- |
| Audited working copy / PATH Trellis | beta.4 / 0.6.17 mismatch; committed scaffold beta.3 | Historical 2026-09-30 observation prior to mini-trellis migration. |
| Claude / Grok / Kimi / OMP | 2.1.284 / 1.0.45 / 2.0.0 / 18.4.4 | Help/version only. |
| PATH Codex launcher | 0.159.2 package lacks Windows optional executable | Launcher failure; cause of missing package unknown. |
| Explicit desktop Codex binary | 0.159.2 help/version pass | Separate working entrypoint; no PATH repair. |
| Five tools x three phase steps | 15/15 meaningful outputs | Local static context rendering. |
| Grok inspect | Rules + three roles; nine project hooks disabled | Discovery only; projectTrusted does not prove fresh trust. |
| Kimi roles / OMP model declarations | Present in local source | Native invocation/model resolution unverified. |
| Five fresh sessions, hooks, permissions, resume | Not run | **UNVERIFIED**. |
| Installed application and updater | Not run | **UNVERIFIED**. |

The 2026-09-07 beta.3 reconstruction receipt is historical. Its original guide
is retained at
`.trellis/research/archive/2026-09/09-30-audit-harness-guidance/legacy/execution/guide-2026-09-07.md`.
That isolated init succeeded then; its skills-only Kimi route and Grok argv
assumptions are not current acceptance.

### Approved implementation acceptance on 2026-09-30

The approved T08-A run passed the local checks in effect on that date.
Its historical results are in
`.trellis/research/archive/2026-09/09-30-audit-native-acceptance/legacy/execution/result.md`.
The parent report and independent review are under
`.trellis/research/archive/2026-09/09-30-evergreen-five-harness-audit/legacy/execution/`.
These ignored receipts may be absent in another checkout. They do not establish
current CI, authenticated sessions or installed application behavior.

## Deterministic and scheduled gates

Run `just check` from the workspace root for formatting, Clippy, release graph
and instruction checks. `just ci` also runs the regression tests. To isolate
the harness steps, run these commands in the Git checkout:

```sh
python -B -X utf8 scripts/check-harness-contracts.py
python -B -X utf8 -m unittest discover -s .trellis/scripts/tests
```

The checker requires all three instruction pairs, this guide and the
[harness contract](../.trellis/spec/cross-layer/harness-contracts.md).
It also checks additional tracked and nonignored instructions in the working
tree, sibling imports, local Markdown links and concrete repository paths.
Generated adapters are not prerequisites. The tests use disposable repositories
and renderer fixtures. Neither command launches an AI session.

For Dashboard changes, `python scripts/test-native-timezones.py` checks UTC,
America/Chicago and Asia/Shanghai. Workflow syntax has a separate `actionlint`
check. The independent security audit checks the root `Cargo.lock` on its
weekly or manual trigger. Keep the command, version, revision, exit status and
raw audit output. A local syntax check does not establish hosted execution.

## Sources and durable writeback

- `.trellis/spec/cross-layer/harness-contracts.md`: executable project contract.
- `.trellis/research/archive/2026-09/09-30-evergreen-five-harness-audit/research/harness-audit.md`: archived 2026-09-30 audit.
- Official Codex subagents: https://developers.openai.com/codex/subagents
- Native CLI help and installed role/task-executor sources: dated audit receipts.

Project docs/specs are the approved durable target. Global skills, Basic Memory,
external generators, installation/trust changes, authenticated sessions and
hosted workflow dispatch need their own authorized scope.
