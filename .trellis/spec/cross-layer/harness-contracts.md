# Harness Contracts

## 1. Scope / Trigger

Applicability: Claude Code, Codex, Grok Build, Kimi Code, and Oh My Pi (OMP).
Use this contract when changing instruction imports, phase rendering, model
routing, or verification gates. Version-scoped observations live in
`docs/harness-workflows.md`. This contract does not authorize native model calls,
installation, trust changes, permission changes, or global skill edits.

## 2. Signatures

- `resolve_effective_platform(platform: str, config: dict) -> str`.
- `filter_platform(content: str, platform: str) -> str` consumes the resolved ID.
- `python -B -X utf8 scripts/check-harness-contracts.py [--root PATH] [--native-only]`.
- Legacy `CLIAdapter` (`cli_adapter.py`) and `.trellis/workflow.md` task dispatch
  were retired when `.trellis/` migrated to `mini-trellis`.

## 3. Contracts

`AGENTS.md` owns application rules. Each `CLAUDE.md` imports its sibling file.
Only the root import may include a loading note. Read unloaded scopes explicitly.
Generated ignored adapters are not durable policy storage.

The checkout requires root, native, crates, src and src-tauri guidance. It also
checks other indexed and nonignored instructions and the workflow guide. Only
`--native-only` selects the Git-free export contract: root, native and crates
instruction pairs, `docs/harness-workflows.md` and this spec. Check Markdown
links in those documents, all concrete nested rule paths and inline native and
crates paths in shared documents. Keep checkout-only references under the full
gate. Missing files never select the export mode.

Resolve short platform IDs (`claude`, `kimi`, `omp`, `dsh`, `codex`) before
calling `filter_platform`. Codex auto/sub-agent and inline remain distinct.
Raw filtering with an unresolved short ID intentionally drops display-label
blocks. Under `mini-trellis`, `.trellis/workflow.md` is absent and
`_read_workflow()` raises `FileNotFoundError`.

Implement/check fallback follows the selected role and matching manifest.
Codex research uses isolated research context and explicit dispatch path; it
must not read implement/check manifests or resolve another session's pointer.
All trellis-check roles self-fix. Independent review requires explicit read-only
authority. Effective permissions come from the live runtime, not a role file
alone. Verify model resolution and account price before cheaper-model delegation.

## 4. Validation & Error Matrix

| Condition | Required behavior |
| --- | --- |
| skip_permissions=False | No implicit native approval/mode token. |
| Distinct Grok resume IDs | Distinct arrays retain each exact ID. |
| Canonical ID with its matching scaffold workflow | Resolver/filter retain required content regardless of internal label spelling. |
| Heading-only phase output | Fail deterministic test even if command exits 0. |
| Missing required scope, blank guidance, bad sibling import or missing in-scope rule path | Structural gate fails. |
| Both legacy directories absent in a checkout | Fail the default check even if neither directory was indexed. |
| Missing research task context | Ask coordinator; do not guess or load write manifests. |
| Missing native evidence | Report UNVERIFIED; static checks do not establish execution. |
| Security audit finding | Preserve nonzero result and receipt; no silent exception. |

## 5. Good / Base / Bad Cases

- Good: Grok false argv contains no approval flag, and named resume retains ID.
- Base: Kimi omitted default maps to `--yolo` while keeping its native meaning.
- Bad: translating the same Boolean into Kimi `--auto` or accepting heading-only
  output because phase extraction exited successfully.

## 6. Tests Required

Run the full `.trellis/scripts/tests/test_*.py` suite. Phase tests cover
platform label resolution, Codex modes, fixture-backed extraction, raw
heading-only negative baselines, and explicit missing-workflow behavior under
`mini-trellis`. Structural fixtures must exercise both modes with missing and
invalid guidance, broken links, unindexed scopes and a Git-free export. Keep
the `mini-trellis` slash-command and scoped-doc cases.

Run `just ci` for the default desktop and `just native-ci` for the Rust host.
Each retains shared checks and its own three-timezone regression. Rehearse the
export with `just native-standalone OUTPUT` after changing its inputs.
Dependency audits run independently and retain failures. Hosted CI, installed
sessions, signed updates and external rollback remain separate evidence.

## 7. Failure Pattern and Correct Pattern

Incorrect: pass `claude` directly to a low-level filter over `Claude Code`
markers and accept its heading-only result. Correct: resolve the effective
platform, filter, then assert manifest or dispatch content for the requested step.

Incorrect: report workspace-write enforcement from TOML while the live parent
uses full access. Correct: record the effective runtime and explicit role scope.
