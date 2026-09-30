# Harness Contracts

## 1. Scope / Trigger

Applicability: Claude Code, Codex, Grok Build, Kimi Code, and Oh My Pi (OMP).
Use this contract when changing instruction imports, phase rendering, CLIAdapter
argv, model routing, or verification gates. Version-scoped observations live in
`docs/harness-workflows.md`. This contract does not authorize native model calls,
installation, trust changes, permission changes, or global skill edits.

## 2. Signatures

- `CLIAdapter.build_run_command(..., skip_permissions: bool = True) -> list[str]`.
- `CLIAdapter.build_resume_command(session_id: str) -> list[str]`.
- `resolve_effective_platform(platform: str, config: dict) -> str`.
- `filter_platform(content: str, platform: str) -> str` consumes the resolved ID.
- Every delegated task starts with `Active task: <task path>`.

## 3. Contracts

`AGENTS.md` owns application rules. Each `CLAUDE.md` imports its sibling file.
Nested scopes must be read explicitly when the native loader has not loaded them.
Generated ignored adapters are not durable policy storage.

Grok launch false omits approval flags; true/default adds `--always-approve`.
Kimi launch false omits mode flags; true/default adds `--yolo` (Ask When Needed).
Never substitute Kimi `--auto` (Never Ask). Grok named resume preserves the exact
ID after `--resume` and adds no approval flag. Other platform argv and the public
default remain unchanged.

Resolve short platform IDs before filtering with the matching scaffold workflow.
Display-label aliases are valid when that resolver/workflow pair supports them;
committed beta.3 uses canonical labels and the separately updated local beta.4
uses display labels. Tests assert real workflow content across both pairs without
requiring identical internal strings. Codex auto/sub-agent and inline remain
distinct. Require manifest, dispatch and active-task content, with balanced
opening/closing markers.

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
| Broken CLAUDE sibling import or missing tracked rule path | Structural gate fails. |
| Missing research task context | Ask coordinator; do not guess or load write manifests. |
| Missing native evidence | Report UNVERIFIED; static checks do not establish execution. |
| Security audit finding | Preserve nonzero result and receipt; no silent exception. |

## 5. Good / Base / Bad Cases

- Good: Grok false argv contains no approval flag, and named resume retains ID.
- Base: Kimi omitted default maps to `--yolo` while keeping its native meaning.
- Bad: translating the same Boolean into Kimi `--auto` or accepting heading-only
  output because phase extraction exited successfully.

## 6. Tests Required

Run the full `.trellis/scripts/tests/test_*.py` suite. Adapter tests cover false,
true, default, exact named resume and unaffected platforms. Phase tests cover
five IDs, actual workflow aliases, Codex modes, guards and marker balance. Keep
raw heading-only negative fixtures. Run task-only tests against the committed
runtime before delivery when unrelated scaffold changes remain unstaged.
Structural fixtures
must prove broken imports and missing documented tracked paths fail.

The broad gate includes product, Python, structural and three-timezone checks.
Dependency audits run independently and retain failures. Node 22 and Rust 1.88
remain the supported pair. Supplemental local versions, hosted CI, native
sessions and signed updates are separate evidence boundaries.

## 7. Failure Pattern and Correct Pattern

Incorrect: pass `claude` directly to a low-level filter over `Claude Code`
markers and accept its heading-only result. Correct: resolve the effective
platform, filter, then assert manifest or dispatch content for the requested step.

Incorrect: report workspace-write enforcement from TOML while the live parent
uses full access. Correct: record the effective runtime and explicit role scope.
