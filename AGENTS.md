<!-- TRELLIS:START -->
# mini-trellis

This project uses mini-trellis as a memory layer. Working knowledge lives under `.trellis/`:

- `.trellis/spec/` — durable contracts (short markdown; read `index.md` first)
- `.trellis/research/` — cross-task research by recurring question (`<topic>.md`; `README.md` is not a topic)
- `.trellis/workspace/` — per-developer journals

Save project knowledge with `/mini-trellis:remember` (Claude/OpenCode), `/mini-trellis-remember` (Pi/OMP/Kiro/Antigravity/Droid/Trae), `$mini-trellis-remember` (Codex/ZCode), or the `mini-trellis-remember` skill (Cursor and DeepSeek Harness). Before proposing a design, changing existing behavior, or answering how this project does something, use the relevant project knowledge. If the current context is insufficient, check `.trellis/index.md` and open the entries that apply. Use `mini-trellis mem recall` when project documents may fill the remaining gap, or `--source history` for original dialogue. If evidence is still insufficient, try one query rewrite grounded in a project term. Stop when the evidence suffices, and skip lookup for unrelated work. Promote lasting boundaries into spec with `mini-trellis-update-spec`.

When the user confirms or corrects a project rule, save it through remember even without an explicit “remember” request, unless they ask not to save. An agreed future policy is recorded as agreed, not implemented. Save findings with evidence that another task can use for a specific decision. Questions, reviews, ordinary edits and unconfirmed proposals need no new record. New installs write notes without an automatic git commit; use `mini-trellis doctor` to check host wiring and `mini-trellis refresh --dry-run` before refreshing assets.

Keep one current rule in the document that already owns it. Preserve conditions with their rules: “when X, do not Y” must not become “never Y.” Unconfirmed scope, exceptions, and implementation choices stay open or are labeled as inference, not added to the contract.

For a confirmed update, use remember to edit the existing topic, verify the saved section once and finish. A journal entry is optional, including in older installations whose stock mini-memory guide required one. For the same event and outcome, link to the original entry as written. For a separate entry requested by the user or a new milestone worth dating, record it and check the entry/index row. Keep status, tests and next steps in the existing plan or report. Complete these authorized steps in the same turn without asking again between writes. Reuse returned file contents while unchanged instead of repeating reads. Journal-only success is not topic success; report partial writes accurately. New notes follow the requested or discussion language; updates preserve the document language.

For a memory-only update, reply with one short sentence linking the actual files updated; expand for conflicts or partial writes. In a development task, include the links briefly with the requested result. Update affected README/docs/spec/research descriptions, including stale implementation status, in the same turn as the code. This maintenance needs no separate remember request or new journal entry.

When recall excerpts already answer the question with source and qualifiers, cite them and stop. Expand only missing context; do not repeat a lookup or fall back to dialogue-only `search` merely to reconfirm sufficient evidence.

Use project knowledge or supply Markdown/text exports when working with earlier ZCode, Kiro, or OMP conversations. To organize selected past sessions or supplied exports into project knowledge, use `mini-trellis-session-insight`, update existing documents, and preserve sources.

mini-trellis does not create or drive tasks.

Managed by mini-trellis. Edits outside this block are preserved.
<!-- TRELLIS:END -->

# Repository Guidelines

## Instruction files

`AGENTS.md` is the single source of truth. Each `CLAUDE.md` only imports the
`AGENTS.md` beside it.

- Root `AGENTS.md` holds the rules for the whole repository.
- `native/AGENTS.md` covers the NSH desktop. `crates/AGENTS.md` covers shared
  operations and the helper. Read both when changing a native operation.
- `src/AGENTS.md` covers React/TypeScript. `src-tauri/AGENTS.md` covers the
  Tauri host. Read it too when a shared change affects that host.
- Codex loads one instruction file per directory, from the repository root down to
  your working directory. It does not load a file below that directory.
- Claude Code loads the root `CLAUDE.md` at launch. It loads a nested `CLAUDE.md`
  when it reads a file in that directory.
- Before editing a subtree, read its instructions if they are not in context.
- Grok Build, Kimi Code, and Oh My Pi (OMP) also load this repository. Discovery
  routes, ignored-adapter reconstruction, model and permission controls, and
  native evidence boundaries for all five harnesses live in
  `docs/harness-workflows.md`. Do not duplicate those adapter details here.

## What this repo is

PromptHub Desktop manages prompts, versions and platform rules locally. Tauri 2
remains the default desktop. Its React frontend in `src/` calls `src-tauri/`
through the Runtime Bridge (`src/runtime`). The opt-in Rust desktop in `native/`
uses NSH on GPUI Fast and calls core directly. Both hosts and `crates/helper/`
share `crates/core/`. `ref/PromptHub` is the read-only Electron reference.

## Navigation

Read `./code_map.md` and use its search anchors before a repository-wide search.
`src/` and `src-tauri/` each have their own `code_map.md`. Five-harness
startup, recovery, and native limits: `docs/harness-workflows.md`.

## Verification gates

Run every recipe from the repository root. Run `just --list` for the full recipe
list.

| Change                   | Run before you report the work as done            |
| ------------------------ | ------------------------------------------------- |
| Frontend (`src/**`)      | `just frontend-build` and `just frontend-test`    |
| Tauri host (`src-tauri/**`) | `just legacy-fmt-check`, `just legacy-clippy`, `just legacy-test-rust` |
| Native desktop (`native/**`) | `just ci` |
| Shared Rust (`crates/**`) or both desktops | `just ci` and `just legacy-ci` |
| Harness / instructions | `just test-harness`, `just check-harness` and, in a full checkout, `just legacy-check-harness` |
| Dashboard date handling | `just test-timezones` for GPUI, `just frontend-test-timezones` for React, plus the affected desktop gates |
| Workflow YAML | `actionlint` plus the affected recipe checks |
| Broad or cross-boundary | `just legacy-ci`, plus `just ci` when native or shared code changes |
| Standalone build inputs or guidance | `just native-standalone OUTPUT` with a fresh external output directory |

Keep unqualified desktop recipes on the GPUI toolchain in `native.just`.
Use `frontend-*` or `legacy-*` for React and Tauri checks in the full checkout.

While you iterate, use a narrower command: `npx vitest run <path>` for one
frontend test file, or `cargo test --locked -p prompthub-core <name>`
for one backend test.

## Cross-boundary contract

- Only the React frontend uses the Runtime Bridge. Keep all `@tauri-apps/api`
  imports, backend calls and event subscriptions in `src/runtime`.
- Tauri wire names are `domain.action`. These adapters return `CommandResult<T>`.
  Preserve the string codes in `crates/core/src/error.rs` across both desktops
  and the helper.
- Keep `crates/core/` and `crates/helper/` independent of desktop runtimes.

## Code conventions

- Write code comments and docs in English.
- Keep the existing `Req N.M` and `Requirement N` comments when you edit nearby
  code. Do not invent a new number. When the source spec is absent, verify the
  behavior against the tests and the implementation.

## Safety and permissions

- Never edit `ref/PromptHub/**`. It is a read-only reference implementation.
- Never hand-edit generated output: `dist/`, `target/`, `native/target/**`,
  `src-tauri/target/` or `src-tauri/gen/schemas/`.
- Keep Tauri as the default and retain its gates until all three platforms
  qualify and all six archived rollback sets have been verified externally.
  See `migration/native/README.md` for the installed checks and rollback limits.
- Treat `.trellis/workspace/**` as session and journal state. Use the Trellis
  scripts for task lifecycle changes.
- Outbound requests (AI calls, media download, sync) must pass the backend SSRF
  policy (`SSRF_BLOCKED`). Do not weaken it.
- Updater signing keys (`*.key`, `*.pem`) are secrets and are gitignored. Never
  commit them. The `pubkey` in `src-tauri/tauri.conf.json` is a placeholder.
- Ask before a destructive or production operation: a sync or backup delete, a
  data-path change, a schema change, updater signing, or work with real
  credentials.

## Scope

This rewrite does not migrate old Electron data. The desktop distribution owns
the limited local helper used by `skills/prompthub/`. General-purpose CLI and
Web products remain outside the scope of this repository.

## Agent skills

### Issue tracker

Issues live in GitHub Issues on `bahayonghang/PromptHub` via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Default five canonical triage roles (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context layout (root glossary and ADRs created lazily). See `docs/agents/domain.md`.

