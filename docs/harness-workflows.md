# Five-harness project workflows

Observed 2026-09-30. The audited working copy contains a pre-existing,
uncommitted Trellis **0.7.0-beta.4** update. The committed scaffold at audit HEAD
bf3946c is **0.7.0-beta.3**. This task preserves that separate update without
including it in delivery. PATH Trellis CLI **0.6.17** warns that it is older
than the local project. These are dated local observations.

## Shared authority and reconstruction

Applicability: Claude Code, Codex, Grok Build, Kimi Code, and Oh My Pi (OMP).
`AGENTS.md` is the application authority. Root, `src/`, and `src-tauri/`
`CLAUDE.md` import their sibling `AGENTS.md`. Only the root import file adds
a Claude loading note. Read nested instructions when working in that layer.

Generated `.claude/`, `.codex/`, `.grok/`, `.kimi-code/`, `.omp/`, and `.agents/`
trees are gitignored. Durable rules belong here or in `.trellis/spec/`.
The role routes below describe the inspected local adapters. A new checkout
must establish its generated adapter versions before using those observations.
Do not hand-edit one ignored adapter as the only repair. An external generator
or a global skill change needs its own selected target and authorization.

Before reconstruction, compare `.trellis/.version` with `trellis --version`
and inspect `trellis init --help`. The current PATH CLI is not a matching
generator. Do not silently install a replacement. Once the exact generator is
approved, the candidate command is:

```sh
trellis init --claude --codex --grok --kimi --omp --skip-existing
```

`--skip-existing` does not repair existing drift. `--force` can overwrite
tracked managed templates and is not the recovery default. Test a proposed
reconstruction in an isolated checkout before applying it to this tree.

## Entrypoints and context routes

| Harness | Local entrypoint and role files | Task context |
| --- | --- | --- |
| Claude Code | `CLAUDE.md`; `.claude/agents/trellis-{implement,check,research}.md`; `.claude/settings.json` | Hook injection when hooks actually fire; otherwise explicit role fallback. |
| Codex | Root-to-cwd `AGENTS.md`; `.codex/agents/trellis-{implement,check,research}.toml`; `.codex/hooks.json`; `.agents/skills/` | Trusted SubagentStart injection or role-specific pull. Nested instructions below cwd require an explicit read. |
| Grok Build | `AGENTS.md` and `CLAUDE.md` discovered by inspect; `.grok/agents/trellis-{implement,check,research}.md` | Explicit pull; the nine local Claude-compatible project hooks were disabled. |
| Kimi Code | `.kimi-code/agents/trellis-{implement,check,research}.md` plus matching `.kimi-code/skills/trellis-*/SKILL.md` | Current definitions request custom-agent dispatch and explicit pull. File presence does not prove native discovery or invocation. |
| OMP | `.omp/agents/trellis-{implement,check,research}.md`; `.omp/commands/`; `.omp/extensions/trellis/index.ts` | Extension injection when active; otherwise explicit role fallback. |

Every dispatch begins with `Active task: <path>`. Implement/check children must
be told they already have that role and must not recursively spawn the same role.

### Implement and check fallback

Follow the selected native role. Use a complete injected payload when available.
If a saved full-hook-output path is advertised, read that file first. Otherwise
use the dispatch task path; use `task.py current --source` only where the native
role allows that fallback. Ask the coordinator if neither resolves. Read the
corresponding `implement.jsonl` or `check.jsonl`, skipping seed rows without a
`file` field, then `prd.md`, `design.md`, and `implement.md` when present.
For an uncurated manifest, list relevant specs with
`python .trellis/scripts/get_context.py --mode packages` and select by scope.

### Research fallback

Research has a separate context and write boundary. The current Codex research
role accepts injected research context or the explicit dispatch task path. It
prohibits `task.py current` and loading `implement.jsonl` or `check.jsonl`.
Ask the coordinator for a missing path. Read the research question, relevant
source/specs and write findings only under `<task>/research/`. Do not apply the
implement/check fallback to a role that prohibits it.

## Workflow renderer contract

CLI callers use `claude`, `codex`, `grok`, `kimi`, and `omp`. The local beta.4
resolver maps `claude`, `kimi`, and `omp` to `Claude Code`, `Kimi Code`, and
`Oh My Pi` marker labels. The committed beta.3 workflow uses canonical labels.
Validate each resolver with its matching workflow. Matching normalizes case and
separators. Codex defaults to `codex-sub-agent`; explicit inline mode selects
`codex-inline`.

Use `resolve_effective_platform` before `filter_platform`. A direct low-level
filter call with an unresolved short ID can intentionally omit display-label
blocks. Do not revert working aliases or require one literal marker spelling.
Opening and closing marker lists must balance. Extracted steps 1.3, 2.1, and
2.2 must contain their manifest/dispatch/task guards; heading-only output fails.

```sh
python -B -X utf8 -m unittest discover -s .trellis/scripts/tests -p 'test_*.py'
```

Run the tests after regeneration. Preserve historical failure receipts.

## Kimi generator conflict

Applicability: observed local beta.4 adapters and Kimi Code 2.0.0. These ignored
adapter definitions are separate from the committed beta.3 scaffold.
Generated custom-agent Markdown and role skills now describe custom-agent
routing. The generated meta reference at
`.agents/skills/trellis-meta/references/platform-files/platform-map.md` still
claims Kimi has no agent directory. That skills-only claim is stale for this
checkout. Use the observed role definitions and explicit pull route above;
native acceptance remains **UNVERIFIED**. Repairing the external generator is
separate scope. An ignored edit would not make the correction reproducible.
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

## Permissions and CLIAdapter argv

Applicability: argv construction in `.trellis/scripts/common/cli_adapter.py`.
The public `skip_permissions=True` default and signatures are retained.
Native mode execution requires its own approved scenario.

| Harness/action | False | True or omitted default |
| --- | --- | --- |
| Grok launch (1.0.45) | No approval-mode flag | `--always-approve` |
| Kimi launch (2.0.0) | No mode flag | `--yolo` (Ask When Needed) |

Grok help has no `--yolo`. Kimi `--auto` means Never Ask and must not replace
`--yolo`. The shared Boolean does not imply equivalent native permissions.
Grok named resume uses `--resume <exact session_id>` with no approval flag;
`--continue` selects the most recent session. Kimi resume keeps
`--session <session_id>`. OMP uses native `task`; CLIAdapter refuses agent launch.
Other platforms retain their established argv, including the Claude true-path
`--dangerously-skip-permissions` token.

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

All local `trellis-check` roles inspect and self-fix. Independent read-only
review needs explicit read-only dispatch authority. A task or a question is not
implementation approval. Apply explicit approval only to agreed files and
behavior; changed shared contracts reopen review.

## Dated evidence and limitations

The 2026-09-30 audit receipts are under
`.trellis/tasks/archive/2026-09/09-30-evergreen-five-harness-audit/research/evidence/`.
Implementation receipts are in each corresponding child's `<task>/execution/`.

| Check | Observed result | Boundary |
| --- | --- | --- |
| Audited working copy / PATH Trellis | beta.4 / 0.6.17 mismatch; committed scaffold beta.3 | Pre-existing local upgrade; reconstruction not rerun. |
| Claude / Grok / Kimi / OMP | 2.1.284 / 1.0.45 / 2.0.0 / 18.4.4 | Help/version only. |
| PATH Codex npm launcher | 0.159.2 package lacks Windows optional executable | Launcher failure; cause of missing package unknown. |
| Explicit desktop Codex binary | 0.159.2 help/version pass | Separate working entrypoint; no PATH repair. |
| Five tools x three phase steps | 15/15 meaningful outputs | Local static context rendering. |
| Grok inspect | Rules + three roles; nine project hooks disabled | Discovery only; projectTrusted does not prove fresh trust. |
| Kimi roles / OMP model declarations | Present in local source | Native invocation/model resolution unverified. |
| Five fresh sessions, hooks, permissions, resume | Not run | **UNVERIFIED**. |
| Native WebView, isolated migration/import, installer/updater | Not run | **UNVERIFIED**. |
| Supported Node 22 / Rust 1.88 acceptance | Not run in audit | Node 26.7.0 / Rust 1.98.0 results are supplemental. |

The 2026-09-07 beta.3 reconstruction receipt is historical. Its original guide
is retained at
`.trellis/tasks/archive/2026-09/09-30-audit-harness-guidance/execution/guide-2026-09-07.md`.
That isolated init succeeded then; its skills-only Kimi route and Grok argv
assumptions are not current acceptance.

### Approved implementation acceptance on 2026-09-30

The final approved T08-A run used isolated Node 22.23.3, npm 10.9.9 and
Rust 1.88.0. `npm ci` and the complete `just ci` passed. The gate ran 35 Python
tests, 26 calendar tests in each of three timezones, the frontend build and
512 frontend tests, Rust formatting/Clippy, and 586 Rust tests. One existing
live-provider test remains ignored because it needs explicit credentials and
provider approval. No authenticated harness or native app session ran.

The result and exact receipt paths are recorded in
`.trellis/tasks/archive/2026-09/09-30-audit-native-acceptance/execution/result.md`.
The parent implementation report and independent review are under
`.trellis/tasks/archive/2026-09/09-30-evergreen-five-harness-audit/execution/`.
The user subsequently approved T05's expanded handoff and pointer-preserving
promotion. Its deterministic implementation and the final reviewer regression
pass the complete gate. The parent report records exact receipts and source
fingerprints. Hosted CI and T08-B/C native scenarios remain unverified; passing
local checks and task archival do not close them.

## Deterministic and scheduled gates

`just test-harness` runs the Python regressions. `just check-harness` checks
shared instruction imports and documented repository rule paths. It does not
require ignored native adapters. `just test-timezones` starts separate processes
for UTC, America/Chicago and Asia/Shanghai. All three recipes join the existing
product checks in `just ci`. PR CI provisions Python and uses Node 22/Rust 1.88.
Workflow syntax has a separate actionlint check.

The security-audit workflow has independent npm/Cargo jobs with weekly and manual
triggers. Both retain command/version/revision/exit receipts and raw audit output.
No provider credentials or hosted dispatch are part of local verification.
A YAML or actionlint pass does not establish an actual hosted run.

## Sources and durable writeback

- `.trellis/spec/cross-layer/harness-contracts.md`: executable project contract.
- `.trellis/tasks/archive/2026-09/09-30-evergreen-five-harness-audit/research/harness-audit.md`: current audit.
- Official Codex subagents: https://developers.openai.com/codex/subagents
- Native CLI help and installed role/task-executor sources: dated audit receipts.

Project docs/specs are the approved durable target. Global skills, Basic Memory,
external generators, installation/trust changes, authenticated sessions and
hosted workflow dispatch need their own authorized scope.
