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
- `python -B -X utf8 scripts/check-harness-contracts.py [--root PATH]`.
- `python -B -X utf8 -m unittest discover -s .trellis/scripts/tests`.

## 3. Contracts

`AGENTS.md` owns application rules. Each `CLAUDE.md` imports its sibling file.
Only the root import may include a loading note. Read unloaded scopes explicitly.
Generated ignored adapters are not durable policy storage.

Require instruction pairs at the root, in `native/` and in `crates/`, plus
`docs/harness-workflows.md` and `.trellis/spec/cross-layer/harness-contracts.md`.
Use Git to discover additional tracked and nonignored instructions present in
the working tree. A removed optional pair must not remain mandatory just
because it is still indexed. Check local Markdown links relative to their
document. Inline paths are repository-relative unless prefixed with `./` or
`../`. Exclude ignored adapters and historical memory receipts.

Resolve short platform IDs (`claude`, `kimi`, `omp`, `dsh`, `codex`) before
calling `filter_platform`. Codex auto/sub-agent and inline remain distinct.
Raw filtering with an unresolved short ID intentionally drops display-label
blocks. Use explicit workflow fixtures for extraction. The memory layer
supplies project knowledge, not task assignments.

Use the dispatched scope and context. Keep research isolated from write
authority. Independent review requires explicit read-only authority.
Effective permissions come from the live runtime, not a role file alone.
Verify model resolution and account price before cheaper-model delegation.

## 4. Validation & Error Matrix

| Condition | Required behavior |
| --- | --- |
| Matching platform marker | Resolve the ID and retain the requested step body. |
| Missing workflow fixture | Raise `FileNotFoundError` with the missing path. |
| Heading-only phase output | Fail deterministic test even if command exits 0. |
| Missing required scope, blank guidance, bad sibling import or missing in-scope rule path | Structural gate fails. |
| Unindexed required scope missing | Fail even if neither instruction file was ever tracked. |
| Git discovery failure or path outside the repository | Report the error and exit nonzero. |
| Missing research context | Ask the coordinator; do not use another session's context. |
| Missing native evidence | Report UNVERIFIED; static checks do not establish execution. |
| Security audit finding | Preserve nonzero result and receipt; no silent exception. |

## 5. Good / Base / Bad Cases

- Good: a new nested scope imports its sibling and links to a local policy.
- Base: the three required pairs and both guides pass without local adapters.
- Bad: a nested file imports a parent, adds rules or links outside the checkout.

## 6. Tests Required

`just check` includes formatting, Clippy, release graph and structural harness
checks. `just ci` includes the Python regressions. Exercise missing and blank
guidance, broken imports and links, additional scopes, ignored adapters,
mini-trellis slash commands and scoped document names. Test platform resolution,
Codex modes, step extraction, heading-only negative cases and an absent input
using fixtures. Keep dependency audits and installed or hosted evidence separate.

## 7. Failure Pattern and Correct Pattern

Incorrect: pass `claude` directly to a low-level filter over `Claude Code`
markers and accept its heading-only result. Correct: resolve the effective
platform, filter, then assert dispatch content for the requested step.

Incorrect: report workspace-write enforcement from TOML while the live parent
uses full access. Correct: record the effective runtime and explicit role scope.
