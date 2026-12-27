# Five-harness project workflows

Observed 2026-09-30 (historical audit baseline), subsequently migrated to
`mini-trellis`. Under `mini-trellis`, `.trellis/` acts as a memory layer only
(spec, research inbox, and developer journals); it does not create or drive
tasks, and legacy task/workflow runtime files (the old version marker, workflow
guide, `task.py`, and `cli_adapter.py`) were retired. Managed memory-layer
assets are tracked in `.trellis/.mini-trellis-manifest.json`.

## Shared authority and reconstruction

Applicability: Claude Code, Codex, Grok Build, Kimi Code, and Oh My Pi (OMP).
`AGENTS.md` owns application rules. The root, `native/`, `crates/`, `src/` and
`src-tauri/` each require an `AGENTS.md` and a `CLAUDE.md` that imports it.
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

`.trellis/scripts/common/workflow_phase.py` remains shipped in `mini-trellis`
and maps canonical short IDs (`claude`, `kimi`, `omp`, `dsh`) to their display
marker labels (`Claude Code`, `Kimi Code`, `Oh My Pi`, `DeepSeek Harness`),
while Codex defaults to `codex-sub-agent` and explicit inline mode selects
`codex-inline`. Because `mini-trellis` retired the legacy workflow guide,
`test_workflow_phase.py` verifies `resolve_effective_platform`,
`filter_platform`, `_parse_marker`, and fixture-backed extraction directly
without assuming a repository workflow guide.

Use `resolve_effective_platform` before `filter_platform`. A direct low-level
filter call with an unresolved short ID intentionally omits display-label
blocks.

```sh
python -B -X utf8 -m unittest discover -s .trellis/scripts/tests -p 'test_*.py'
```

Run the tests after updates. Preserve historical failure receipts.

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

## Permissions and CLIAdapter argv (historical)

The legacy `CLIAdapter` helper (`cli_adapter.py`) was retired during the
`mini-trellis` migration because `mini-trellis` does not spawn CLI agents. The
native CLI permission observations recorded on 2026-09-30 remain below as
dated reference; native mode execution still requires its own approved scenario.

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

The 2026-09-30 audit receipts are archived under
`.trellis/research/archive/2026-09/09-30-evergreen-five-harness-audit/research/evidence/`.
Legacy implementation receipts live in each archived topic's `legacy/execution/`.

| Check | Observed result | Boundary |
| --- | --- | --- |
| Audited working copy / PATH Trellis | beta.4 / 0.6.17 mismatch; committed scaffold beta.3 | Historical 2026-09-30 observation prior to mini-trellis migration. |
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
`.trellis/research/archive/2026-09/09-30-audit-harness-guidance/legacy/execution/guide-2026-09-07.md`.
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
`.trellis/research/archive/2026-09/09-30-audit-native-acceptance/legacy/execution/result.md`.
The parent implementation report and independent review are under
`.trellis/research/archive/2026-09/09-30-evergreen-five-harness-audit/legacy/execution/`.
The user subsequently approved T05's expanded handoff and pointer-preserving
promotion. Its deterministic implementation and the final reviewer regression
pass the complete gate. The parent report records exact receipts and source
fingerprints. Hosted CI and T08-B/C native scenarios remain unverified; passing
local checks and task archival do not close them.

## Deterministic and scheduled gates

`just test-harness` runs the Python regressions. `just check-harness` checks
the native source tree, including the shared crates. `just legacy-check-harness`
checks all five required scopes, additional tracked and nonignored instructions,
and documented repository paths. It does not require ignored adapters. Missing
React or Tauri instructions fail the full check even when both directories are gone.

Run `just legacy-ci` for Tauri, including the React Dashboard check
(`just frontend-test-timezones`). Run `just ci` for the GPUI host. It
combines `just native-check`, `just native-timezones` and shared checks without
building the web frontend. Both Dashboard checks cover UTC, America/Chicago and
Asia/Shanghai. Run both gates for shared changes. Workflow syntax has a separate
actionlint check.

For a standalone rehearsal, run `just native-standalone OUTPUT` from the
checkout with a fresh external directory. To repeat the instruction check
against that export, run:

```sh
python -B -X utf8 scripts/check-harness-contracts.py --root OUTPUT --native-only
```

The export needs both instruction files at the root, in `native/` and in
`crates/`, plus `docs/harness-workflows.md` and
`.trellis/spec/cross-layer/harness-contracts.md`. Include the checker itself
to run it from the export. This explicit mode needs no Git index. It checks
sibling imports, Markdown links and concrete paths in the nested rules. In
shared documents it checks inline paths starting with `native/` or `crates/`;
the full checkout gate checks the remaining repository paths. This rehearsal
does not replace either CI gate or verify an installed rollback.

The security-audit workflow has independent npm/Cargo jobs with weekly and manual
triggers. Both retain command/version/revision/exit receipts and raw audit output.
No provider credentials or hosted dispatch are part of local verification.
A YAML or actionlint pass does not establish an actual hosted run.

## Sources and durable writeback

- `.trellis/spec/cross-layer/harness-contracts.md`: executable project contract.
- `.trellis/research/archive/2026-09/09-30-evergreen-five-harness-audit/research/harness-audit.md`: archived 2026-09-30 audit.
- Official Codex subagents: https://developers.openai.com/codex/subagents
- Native CLI help and installed role/task-executor sources: dated audit receipts.

Project docs/specs are the approved durable target. Global skills, Basic Memory,
external generators, installation/trust changes, authenticated sessions and
hosted workflow dispatch need their own authorized scope.
