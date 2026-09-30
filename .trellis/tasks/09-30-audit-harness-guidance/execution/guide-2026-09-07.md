# Five-harness project workflows

Version-scoped to **Trellis 0.7.0-beta.3** (this project's `.trellis` and the
matching installed CLI). Recorded 2026-09-07.

`AGENTS.md` remains the source of truth for application behavior. Root, `src/`,
and `src-tauri/` `CLAUDE.md` files import the sibling `AGENTS.md`. Nested files
contain only that import. The root file adds a short Claude Code loading note
and does not duplicate application rules. This guide covers how Claude Code,
Codex, Grok Build, Kimi Code, and Oh My Pi (OMP) discover this repository, how
to reconstruct ignored local adapters, and which native claims have evidence.

Generated trees under `.claude/`, `.codex/`, `.grok/`, `.kimi-code/`, `.omp/`,
and `.agents/` are gitignored. They are not the source of truth. Do not
hand-edit them to "fix" Trellis. `trellis update` can overwrite managed
template files, including `.trellis/workflow.md`.

Do not claim all five live sessions passed. File discovery can pass while native
session hook, trust, and permission acceptance remain **UNVERIFIED**.

## Reconstruction from a fresh checkout

Confirm the installed CLI matches the project:

```bash
trellis --version          # expect 0.7.0-beta.3
trellis update --dry-run   # compare project vs CLI; do not apply here
```

On 2026-09-07, `trellis update --dry-run` reported project `0.7.0-beta.3`, CLI
`0.7.0-beta.3`, and npm latest `0.6.16`. Local modifications listed were
`.trellis/workflow.md`, `.trellis/scripts/common/cli_adapter.py`, and
`.trellis/.gitignore`. Do not treat npm latest as this project's version. The
`.gitignore` `reviews/` line is not part of this guide's owned patch.

Candidate reconstruction command:

```bash
trellis init --claude --codex --grok --kimi --omp --skip-existing
```

`--skip-existing` does **not** repair existing drift. If a local adapter file
already exists and is stale, init leaves it. `--force` overwrites tracked
templates, including the local `workflow.md` marker patch and `cli_adapter.py`
argv patch. `--force` is not the recovery default.

A disposable detached worktree of commit `f324b70` (adapters absent) ran that
command plus `-y` (`--yes`) so init did not prompt. Exit code 0. Init skipped
tracked `.trellis/**` and `AGENTS.md`, then created the missing adapter trees.
Codex configuration printed that user-level `features.hooks = true` and a
one-time `/hooks` approval are required for auto-injection; agents keep a pull
fallback without those.

Entrypoints present after that isolated init:

| Harness | Files resolved |
| --- | --- |
| Claude Code | `CLAUDE.md`; `.claude/commands/trellis/continue.md`; `.claude/agents/trellis-implement.md`; `.claude/hooks/session-start.py` |
| Codex | `AGENTS.md`; `.codex/agents/trellis-implement.toml`; `.codex/hooks.json`; `.agents/skills/trellis-start/SKILL.md` |
| Grok Build | `.grok/agents/trellis-implement.md`; `.grok/commands/trellis-continue.md` |
| Kimi Code | `.kimi-code/skills/trellis-start/SKILL.md`; `.kimi-code/skills/trellis-implement/SKILL.md` |
| OMP | `.omp/commands/trellis-continue.md`; `.omp/agents/trellis-implement.md`; `.omp/extensions/trellis/index.ts` |

`.kimi-code/agents/` was absent. `.grok/hooks/` was absent. `grok inspect --json`
on that checkout discovered project `AGENTS.md`, `CLAUDE.md`, and the three
reconstructed Grok agents. Nine Claude-compatible **project** hooks from
`.claude/` were listed and disabled. Inspect on that disposable worktree still
reported `projectTrusted: true` on this installation. That field is discovery
output, not proof that a new machine or a live session accepted trust, hooks,
or permissions. No model was invoked.

## Discovery routes

| Harness | How this repo is loaded | Task-context path |
| --- | --- | --- |
| Claude Code | Nested `CLAUDE.md` `@AGENTS.md` imports. Project hooks in `.claude/settings.json` inject SessionStart / sub-agent context when hooks fire. Per-agent `tools` (and optional `model`) frontmatter in `.claude/agents/*.md`. | Hook injection when present; otherwise the pull fallback below. |
| Codex | Directory-walk of `AGENTS.md` (root then cwd; does not load a file below cwd). Skills under `.agents/skills/`. Native TOML roles in `.codex/agents/` (`sandbox_mode`, optional `model` / `model_reasoning_effort`). | `SubagentStart` injection when hooks are trusted; child-side pull fallback remains. |
| Grok Build | `grok inspect` discovers project `AGENTS.md` and `CLAUDE.md` plus `.grok/agents/*.md`. Native `spawn_subagent`. Claude-compatible **project** hooks are disabled. | Explicit pull. Passive hook stdout is not Claude `additionalContext`. |
| Kimi Code | Project skills under `.kimi-code/skills/`. This Trellis version dispatches built-in `coder` / `explore` / `plan` with those skills. Native `--agent` / `--agent-file` exist on Kimi 0.41.0; init does not write `.kimi-code/agents/`. | Explicit pull. No SessionStart auto-inject. |
| OMP | Extension `.omp/extensions/trellis/` plus `.omp/agents/` and `.omp/commands/`. Native `task` tool. | Extension/hook injection when present; same pull fallback. |

### Explicit task-context fallback

Use this whenever hook injection is absent (Grok, Kimi, disabled Codex hooks,
Windows Claude misses, `--continue` resume, and any class-2 child):

1. Take `Active task: <path>` from the dispatch prompt if present.
2. Else run `python ./.trellis/scripts/task.py current --source` and read
   `Current task:`.
3. If both fail, ask which task to use. Do not guess.
4. Read `<task>/implement.jsonl` or `check.jsonl` (skip rows without `"file"`),
   then `prd.md`, `design.md` if present, `implement.md` if present.
5. If the jsonl has no curated entries, list specs with
   `python ./.trellis/scripts/get_context.py --mode packages` and pick the
   matching domain files. Do not block on a seed-only jsonl.

Every Trellis dispatch prompt starts with
`Active task: <path from task.py current>` before role instructions.

## Local workflow marker patch

Callers pass canonical IDs `claude`, `codex`, `grok`, `kimi`, and `omp`.
`--mode phase --platform` matching is case-insensitive and strips `-`, `_`,
and spaces. Current marker lists write `claude`, `kimi`, `omp`, and `Grok`
(the last matches caller `grok`), plus namespaced Codex IDs `codex-sub-agent`
(default auto/dispatch) and `codex-inline` (skip dispatch;
`trellis-before-dev` / in-session `trellis-check`). Product names such as
Claude Code, Kimi Code, Oh My Pi, and Grok Build stay in prose. Do not put
those product names in marker lists. Opening and closing markers must list
the same IDs.

This is a local managed-template delta. `trellis update` can overwrite
`workflow.md`. After regeneration, rerun:

```bash
python -X utf8 -m unittest discover -s .trellis/scripts/tests -p test_workflow_phase.py
```

Inspect emitted `get_context.py --mode phase` text, not only exit codes.
Heading-only output is a failure.

## Kimi generated-skill correction

Trellis 0.7.0-beta.3 still generates this sentence in
`.kimi-code/skills/trellis-{implement,check,research}/SKILL.md`:

> Kimi Code has no project-level custom sub-agent definitions — only the
> built-in `coder` / `explore` / `plan` sub-agents.

That absolute denial is stale. Installed `kimi --help` lists `--agent <name>`
and `--agent-file <path>`. Native custom agents exist.

This project currently still uses the built-in role route: the main session
dispatches `coder` / `explore` / `plan` and attaches the matching
`.kimi-code/skills/trellis-<role>/SKILL.md`. Isolated init did not create
`.kimi-code/agents/`. Do not treat the generated denial as a capability limit.
Do not edit generated Kimi skills as the source of truth. Changing the external
Trellis generator is a separately selected target.

Kimi ignores Claude-style `model` frontmatter on agent files. Session model
selection is `kimi -m/--model`, not inherited Claude agent YAML.

## Model-selection controls

| Harness | What actually selects the model |
| --- | --- |
| Claude Code | Per-agent frontmatter (`model` optional). Local Trellis agents set `tools` and do not currently set `model`. |
| Codex | Per-agent TOML `model` and `model_reasoning_effort` (commented in the generated Trellis files). `sandbox_mode = "workspace-write"` is set. |
| Grok Build | Session `-m/--model`. Do not assume a Claude-style per-agent model tier. |
| Kimi Code | Session `-m/--model`. Claude agent `model` frontmatter is ignored. |
| OMP | Override, then frontmatter, then parent. Local Trellis agents set `model: pi/task`. Do not assume a per-call model parameter on `task`. |

A cheaper model is a verified cheaper selectable model in the relevant account.
The harness is not a price ranking. No comparative billing trial is required by
this guide.

## Permissions and adapter argv

Applicability: Grok/Kimi argv details apply only to
`.trellis/scripts/common/cli_adapter.py` construction. Other platforms keep
their existing arrays. No generated command in that helper is executed by this
guide.

- **Claude:** adapter `--dangerously-skip-permissions` when
  `skip_permissions=True`. Project hooks live in `.claude/settings.json`.
- **Codex:** `sandbox_mode` on the agent TOML. Hooks need user-level
  `[features].hooks = true` (Codex 0.129+) and a one-time `/hooks` TUI
  approval. Project `config.toml` cannot set that feature flag. Trust the
  project under `[projects]` in `~/.codex/config.toml`.
- **Grok / Kimi adapter:** `skip_permissions=False` omits `--yolo`.
  `skip_permissions=True` (the default) appends `--yolo`. Installed
  `kimi --help` lists `-y, --yolo`. Installed `grok --help` lists
  `--always-approve` and `--permission-mode`, not `--yolo`. Keep the `--yolo`
  token as the local skip-permissions opt-in; do not substitute another flag.
  Live Grok acceptance of `--yolo` is **UNVERIFIED**.
- **Grok named resume:** `grok --resume <session_id>`. Do not use
  `-c` / `--continue` (most recent session). Live resume is **UNVERIFIED**.
- **Kimi resume:** adapter `kimi --session <session_id>`.
- **OMP:** native `task` tool. CLIAdapter refuses a CLI agent run.

## Grok pull route and disabled Claude-compatible hooks

On this repository, `grok inspect --json` (Grok 1.0.22, no model invoked):

- Discovers project `AGENTS.md` and `CLAUDE.md`.
- Discovers project agents `trellis-implement`, `trellis-check`, and
  `trellis-research`.
- Lists nine Claude-compatible **project** hooks from `.claude/` with
  `disabled: true` / `compatibilityStatus: disabled`. The Claude hooks
  compatibility cell is `enabled: false` (source: config).
- `inspect` is a discovery dump. It is not Claude `additionalContext`.

Use explicit pull context for Grok children. Native plan/explore lack a shell;
route test execution to a shell-capable role.

## `trellis-check` is not a read-only audit

The Trellis `trellis-check` agent and skill review changes **and self-fix**.
Do not use that role as an unconstrained read-only audit. Independent review
must be dispatched with explicit read-only authority (for example Grok
plan/explore or a read-only Codex/Claude reviewer).

## Native capability limits

- Fresh-checkout file discovery ≠ live session acceptance.
- Codex hook injection is gated by user config and `/hooks` approval.
- Grok does not run this project's Claude-compatible hooks.
- Kimi native custom agents are not the current Trellis route.
- OMP model routing is override/frontmatter/parent, not a hidden per-call
  argument.
- No native WebView, installer, updater signing, live provider, or five-session
  integration evidence is implied by this document.

## Verification evidence

| Check | Result | Evidence level |
| --- | --- | --- |
| `trellis --version` | `0.7.0-beta.3` | REPRODUCED |
| `trellis init --help` | lists `--claude --codex --grok --kimi --omp` and `--skip-existing` | REPRODUCED |
| `trellis update --dry-run` | project and CLI `0.7.0-beta.3`; npm latest `0.6.16`; local mods `workflow.md`, `cli_adapter.py`, `.trellis/.gitignore` | REPRODUCED |
| Isolated `trellis init --claude --codex --grok --kimi --omp --skip-existing -y` | exit 0; five adapter trees created; listed entrypoints present; `.kimi-code/agents/` and `.grok/hooks/` absent | REPRODUCED (file discovery) |
| `get_context.py --mode phase --step 2.1 --platform claude\|kimi\|omp` | exit 0; not heading-only. Claude and OMP keep hook-inject dispatch plus `implement.jsonl` and `Active task:`. Kimi keeps pull-based `task.py current --source` plus the same dispatch guards. | REPRODUCED (emitted text) |
| `test_workflow_phase.py` / `test_cli_adapter.py` | canonical IDs and Grok/Kimi argv arrays | REPRODUCED (sibling tests; re-run this check) |
| `grok inspect --json` | project rules + three Grok agents; nine project Claude hooks disabled; `projectTrusted: true` on this installation including a TEMP worktree | REPRODUCED (inspect only) |
| `git diff --check` | exit 0 on the working tree | REPRODUCED |
| Native five-session hook/trust/permission acceptance | not run | **UNVERIFIED** |
| Live Grok `--yolo` or `--resume <id>` | not executed | **UNVERIFIED** |
| Kimi native custom-agent Trellis route | not used; init writes skills only | **UNVERIFIED** as a Trellis path |
| Codex `/hooks` approval on a fresh machine | not run | **UNVERIFIED** |
| All five live sessions passed | not claimed | **UNVERIFIED** |

## Applicability

- Application invariants in `AGENTS.md` apply to all five tools.
- Native adapter details in this file apply only to the named harness.
- Local workflow marker IDs apply to `.trellis/workflow.md` consumers
  (`get_context.py --mode phase --platform <id>`). Matching is
  case-insensitive; current lists write `Grok` for caller `grok`.
- Grok/Kimi argv details apply only to `CLIAdapter` construction.
- Project docs remain the durable writeback target. This execution does not
  update Basic Memory, user-global skills, or an external generator.
