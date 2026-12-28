<div align="center">

# PromptHub

**A local-first desktop app for managing AI prompts**

Rewritten on Tauri 2 + React 18 + Rust

[简体中文](./README.md) · English

![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?style=flat-square&logo=tauri&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-1.90+-000000?style=flat-square&logo=rust&logoColor=white)
![React](https://img.shields.io/badge/React-18-61DAFB?style=flat-square&logo=react&logoColor=black)
![TypeScript](https://img.shields.io/badge/TypeScript-5-3178C6?style=flat-square&logo=typescript&logoColor=white)
![SQLite](https://img.shields.io/badge/SQLite-FTS5-003B57?style=flat-square&logo=sqlite&logoColor=white)

![macOS](https://img.shields.io/badge/macOS-000000?style=flat-square&logo=apple&logoColor=white)
![Windows](https://img.shields.io/badge/Windows-0078D6?style=flat-square&logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-FCC624?style=flat-square&logo=linux&logoColor=black)

</div>

---

PromptHub keeps prompts and their revisions in a searchable local library. You can compare model responses, protect private prompts and back up the library.

Your data stays on your own machine by default.

> **Tauri 2 + React remains the default desktop and recovery path on all platforms.**
> The Rust NSH/GPUI Fast host is an [opt-in candidate](#native-candidate).
> The original Electron app in `ref/PromptHub` is read-only.

## Table of Contents

- [Features](#features)
- [Tech Stack](#tech-stack)
- [Prerequisites](#prerequisites)
- [Getting Started](#getting-started)
- [Common Commands](#common-commands)
- [Native candidate](#native-candidate)
- [Continuous Integration](#continuous-integration)
- [Project Structure](#project-structure)
- [Architecture](#architecture)
- [Agent Workflows](#agent-workflows)
- [License](#license)

## Features

### 📝 Prompt Management
- Organize prompts in nested folders, apply tags and edit selections in batches.
- Template variables `{{variable}}`, filled in when copying / testing
- Full-text search powered by SQLite FTS5
- Link other prompts with `@@Title` and keep media references in the definition.
- Use Codex to save non-private prompts, search, read by ID, or append, replace and clear tags on one record with the desktop open, in the tray or fully exited. [Skill installation and usage](skills/prompthub/README.md)

### 🕒 Version Control
- Compare saved revisions or restore one as a new revision without losing earlier history.

### 🤖 AI Testing
- Run saved revisions with Local echo or an OpenAI-compatible endpoint.
- Stream a response, cancel a run or inspect its recorded inputs and output.
- Compare revisions and profiles across test cases, review results and move baseline or candidate labels.

### 💾 Data, Sync & Backup
- Local-first: data stays on your machine by default
- Preview portable `.prompthub` imports, export bundles and manage local backups.
- Export a selected scope as a ZIP.
- WebDAV and S3 connection tests do not schedule background sync.

### 🔐 Privacy & Security
- Master-password protection with AES-256-GCM encryption (scrypt-derived key)
- Private prompts stay out of keyword results and the helper, even when unlocked.
- Cross-platform offline operation: Windows / macOS / Linux

### 🌐 System Integration & i18n
- Global shortcuts, auto-launch, system notifications, tray
- Unmanaged builds have no trusted update source.
- 7 UI languages: Simplified Chinese, Traditional Chinese, English, Japanese, German, Spanish, French

## Tech Stack

| Layer | Technology |
| --- | --- |
| Desktop framework | Tauri 2 |
| Backend | Rust 2021 (rusqlite + FTS5, r2d2 pool, tokio, reqwest/rustls) |
| Frontend | React 18 + TypeScript 5 + Vite 6 |
| State | Zustand |
| Styling | TailwindCSS 3 + PostCSS |
| i18n | i18next + react-i18next |
| Icons | lucide-react |
| Crypto | aes-gcm + scrypt + rand |
| Testing | Vitest + fast-check (frontend), proptest (Rust) |

## Prerequisites

These are build requirements for the default desktop. Installed users do not need Node.js, Rust or `just`. The optional Codex skill uses Python 3.8+ and the matching desktop helper.

- **Node.js** 24 (supported line in `package.json` `engines` and CI)
- **Rust** ≥ 1.90 (with Cargo; required by the locked dependency graph)
- **Tauri system dependencies**: install the platform-specific dependencies per the official docs (WebView2 + MSVC build tools on Windows, Xcode Command Line Tools on macOS, webkit2gtk and friends on Linux). See [Tauri Prerequisites](https://tauri.app/start/prerequisites/).

## Getting Started

```bash
# Clone the repository
git clone https://github.com/bahayonghang/PromptHub.git
cd PromptHub

# Install frontend dependencies
npm install

# Start the desktop dev environment (Vite + native Tauri window)
npm run tauri dev
```

Build a distributable bundle:

```bash
npm run tauri build
```

Artifacts are written to `target/release/bundle/`, producing installers for the host OS (Windows: nsis / msi, macOS: app / dmg, Linux: appimage / deb).

## Common Commands

| Command | Purpose |
| --- | --- |
| `npm run dev` | Start the Vite frontend dev server only (http://localhost:5173) |
| `npm run tauri dev` | Start the full desktop dev environment |
| `npm run build` | Frontend type-check + Vite production build |
| `npm run tauri build` | Build the desktop installer |
| `npm run preview` | Preview the frontend production build |
| `npm run test` | Run frontend Vitest tests |
| `just frontend-deps` | Install React dependencies. |
| `just legacy-fmt` / `just legacy-fmt-check` / `just legacy-clippy` | Format or lint the workspace that includes Tauri. |
| `just legacy-test-rust` | Build the standalone core and helper, then test the Tauri workspace. |
| `just skills-install` | Restore locked project skills from `skills-lock.json` into `.agents/skills/` and `.claude/skills/` (override agents via args) |
| `just test-harness` | Python adapter, phase-renderer and structural-checker regression tests |
| `just legacy-check-harness` / `just legacy-test-skill` | Check the full checkout and legacy sidecar pairing. |
| `just frontend-test-timezones` | Run React Dashboard date regressions in UTC, America/Chicago and Asia/Shanghai. |
| `just frontend-test` | Run the legacy React Vitest suite. |
| `just legacy-ci` | Run the React and Tauri gate, including harness and three-timezone checks. |

## Native candidate

Use a disposable account, synthetic data and Local echo. Copy changes the clipboard and System can change login registration. Quit fully, including the tray, before switching hosts. Both hosts share the Rust core and library ownership.

**Temporary library:** `just dev`, `just gpui-dev` and `just gdev` override `PROMPTHUB_TEST_APP_DATA_ROOT` with a different retained folder on every run. The window identifies the temporary session even after you add prompts. An empty library on the next run does not mean your prompts were deleted. If a search finds nothing, clear the filters instead.

To reopen a retained session, quit fully and use the exact folder printed at launch with the same Release pair. Follow the [Windows recovery example](README.md#native-candidate). Never point a temporary profile at an installed library or a redirected directory.

**Existing library:** `just dev-live` uses the same per-user identity, data directory selection and matching Release helper as the desktop. **It can write to the existing Tauri library and upgrade its schema in place.** A required safety backup must succeed before an upgrade. Unset both `PROMPTHUB_TEST_APP_DATA_ROOT` and `PROMPTHUB_TEST_INSTALL_ROOT` first. The command rejects a test data root and never creates a missing database, changes the pointer or imports data. Ordinary installed first run can still create a missing default library.

If another desktop owns the library, `just dev-live` activates it once. Quit the owner completely, including the tray, before switching. A failed activation does not start another writer. Check the selected location locally in Settings → Data directory. Keep all locations private.

The library supports paged search, list and grid views, favorites and batch editing. Folders and tags scroll separately from the main navigation. Back restores your place in the library unless you changed views, lost access or the prompt disappeared.

Use List to scan titles, summaries and usage counts. Choose Updated, Created, Title or Uses to sort in either view. Choose the same heading again to reverse the direction. Toggle Batch beside the List and Grid icons to select multiple prompts. At larger text sizes, hover over a batch command for its name.

Use Grid to compare descriptions in up to four columns. Prompts without a description show their available type, update date and tags. Zooming or resizing the window changes how many cards fit across the pane. The count and actions stay at the bottom of each card.

Drag the divider to resize navigation in the library and Dashboard. Press Escape to cancel a drag. Tab to the divider and use Left or Right to adjust it. Home or a double-click restores the default width. The native desktop remembers the width locally across restarts. At 760 logical pixels or narrower, navigation switches to icons and restores your choice when space permits. Settings keeps its own fixed layout.

Dashboard separates lifetime totals from local-day activity. Use the command palette to find a prompt or switch views.

Click a row or card once to select it. Choose Edit, double-click its body or press Enter to open Content. Check usage, update time and revision in Metadata. Locked prompts offer read-only Info and keep Copy disabled until you unlock. In Batch, a click, a double-click or a single Enter press toggles membership once. Edit and Info stay disabled. Favorite and Copy leave membership unchanged.

Switch editor tabs with the arrow keys without losing the draft. History compares saved revisions and asks before restoring one. Playground runs a saved version, not your unsaved edits. Choose Local echo to try it without a network request or API key.

In Settings, press Ctrl+F to search all nine categories in the current language. Use the arrow keys and Enter to go to a control. Search looks at public labels and descriptions, not your values. If a setting is unavailable, the result explains what it needs without changing anything. Escape clears the search before returning to the library.

On active Windows 11 build 22621 or later, the top dialog or command palette can blur the workbench beneath it. Text fields and covered dialogs stay solid. Turning off transparency or advanced effects, enabling high contrast or leaving the window switches to a solid panel. Other platforms use solid panels. See the [Windows renderer patch and license](native/vendor/README.md).

The native desktop supports seven languages. System controls depend on your platform. There is no Rules workspace or separate media browser.

Run these developer commands from the repository root with rustup (native Rust 1.100.1, helper 1.90.0), `just` and Python. Leave `RUSTUP_TOOLCHAIN` and `CARGO_TARGET_DIR` unset so each workspace uses its own toolchain and build outputs. Use a new absolute `OUTPUT` directory outside the checkout for each build. `RUNTIME` is the pinned Linux Type 2 AppImage runtime.

| Command | Purpose |
| --- | --- |
| `just deps` | Fetch locked GPUI dependencies and check the helper graph. |
| `just fmt` / `just fmt-check` / `just clippy` | Format, check formatting or lint only the GPUI workspace. |
| `just test-rust` | Run GPUI Rust tests and package replay. |
| `just check-shared` | Check native instructions, the launcher, the shared core and helper. |
| `just check-harness` / `just test-skill` | Check native guidance or test the standalone launcher. |
| `just test` / `just native-test` | Run the GPUI desktop, migration and packaging tests. |
| `just ci` / `just native-ci` | Run the native and shared Rust checks, Dashboard timezones, tests and Release build without React or Tauri. |
| `just test-timezones` / `just native-timezones` | Check Rust Dashboard dates in UTC, America/Chicago and Asia/Shanghai. |
| `just native-check` | Check locked dependencies, lint, test and build the release desktop and helper. |
| `just native-standalone OUTPUT` | Export committed sources without the legacy build inputs. Run `just native-ci` in the new directory to test and build. |
| `just native-debug` | Build for debugging. |
| `just dev` / `just gpui-dev` / `just gdev` | Same as `just native-run`: launch GPUI Release with a fresh isolated library. The printed directory is retained after Quit. |
| `just dev-live` | Open the existing Tauri-selected library with write access. Schema upgrades require a safety backup. |
| `just build` / `just gpui-build` | Same as `just native-build`: build the GPUI Release desktop and helper without Node or Vite. The legacy frontend gate is `just frontend-build`. |
| `just install [OUTPUT]` / `just gpui-install [OUTPUT]` / `just ginstall [OUTPUT]` | Install both binaries under `OUTPUT/bin` or a new temporary prefix. No system registration or replacement. Set `PROMPTHUB_TEST_APP_DATA_ROOT` to a fresh absolute directory before running either binary manually. |
| `just native-windows OUTPUT` | Package Windows x64 NSIS and MSI candidates. |
| `just native-macos OUTPUT` | Package the universal macOS app and DMG. |
| `just native-linux OUTPUT RUNTIME` | Package Linux x86_64 deb and AppImage candidates. |

See [build requirements and retirement gates](migration/native/README.md#reversible-retirement-48). The [evidence index](migration/native/evidence/index.json) records development checks, not installed qualification. Keep Tauri until all targets have installed evidence and signed-off [archive and rollback checks](migration/native/README.md#archive-and-rollback). For recovery, restore only the verified same-format desktop and helper, select their matching launcher and leave the library in place.

## Continuous Integration

The workflow in `.github/workflows/ci.yml` runs on pull requests into `main` or `dev`. Direct pushes do not start that job.

The Tauri job installs Node.js 24 and Rust 1.90, then runs `npm ci` and `just legacy-ci`.
The independent Windows job uses the native toolchain selected by
`native/rust-toolchain.toml`. GPUI Fast 0.1.24 resumes pending frames when
Windows shows a previously hidden window. It requires stable `std::mem::DropGuard`;
the NSH 0.11.0 compiler floor alone is insufficient. Use rustup's Cargo proxy
without a global `RUSTUP_TOOLCHAIN` override. Run `just native-lint`,
`just native-test` or `just native-build` separately as needed. The real
[Windows UIA probe](migration/native/window/Program.cs) requires an unlocked,
disposable English Windows session; CI is not evidence of a presented window.

PR verification also provisions Python and checks workflow syntax with actionlint.
`.github/workflows/security-audit.yml` runs independent npm and Cargo audit jobs
on a weekly schedule or manual dispatch. Each job retains its own receipt and
failure status. Audit findings are not suppressed by a product-test failure.
Run `npm audit --json` and `cargo audit --file Cargo.lock --json` locally
when dependencies change. Local/static passes do not prove hosted CI, native
WebView, fresh harness sessions, or signed updates. Supported toolchain versions
for the default desktop remain Node 24 and Rust 1.90. Audit the independent
native resolution with `cargo audit --file native/Cargo.lock --json`.

The ignored live provider smoke test (`live_openai_compatible_smoke`) stays skipped unless `PROMPTHUB_LIVE_OPENAI_*` is set. The job does not build native installers, drive the desktop UI, or sign updater artifacts. The updater `pubkey` in `src-tauri/tauri.conf.json` is a placeholder.

## Project Structure

```text
PromptHub/
├── AGENTS.md               # Canonical application rules
├── code_map.md             # Search and navigation anchors
├── docs/
│   └── harness-workflows.md  # Five-harness discovery, recovery, and evidence limits
├── .trellis/               # Trellis workflow, specs, and tasks
├── .github/workflows/ci.yml
├── src/                    # React frontend
│   ├── components/         # Layout and view components
│   ├── features/           # Domain modules (prompts / settings / system)
│   ├── locales/            # i18n resources for 7 languages
│   ├── runtime/            # React's Runtime Bridge to Tauri
│   ├── store/              # Zustand state
│   └── theme/              # Theme and design tokens
├── Cargo.toml              # Rust 1.90 workspace and release version
├── crates/
│   ├── core/               # Typed operations, services, storage, ownership and helper protocol
│   └── helper/             # Standalone desktop helper and process tests
├── native/                 # Opt-in NSH/GPUI Fast host and independent Cargo.lock
├── migration/native/       # Replay procedures, package builders and rollback index
├── src-tauri/              # Tauri desktop host
│   ├── src/                # Runtime Bridge commands, events, windows and updater
│   ├── Cargo.toml
│   └── tauri.conf.json
├── ref/PromptHub/          # Read-only reference implementation (original Electron app)
└── .kiro/specs/            # Rewrite requirements / design / tasks specs
```

## Architecture

- **Shared core**: the native candidate calls typed Rust operations directly. The default desktop adapts them to Tauri commands returning `CommandResult<T>` and sends asynchronous notifications through Tauri events.
- **Runtime Bridge**: all frontend backend calls and event subscriptions go through `src/runtime`; components never import `@tauri-apps/api` directly. The bridge also exposes a capability descriptor and short-circuits calls to unavailable capabilities with a structured error.
- **Storage Engine**: a Rust-native persistence layer using bundled SQLite (with FTS5) and an r2d2 connection pool, with timestamps normalized to UTC milliseconds / ISO 8601.

> The redesigned storage layer does not migrate data from the Electron build. The desktop installer provides the local helper used by the [PromptHub skill](skills/prompthub/SKILL.md). General-purpose CLI and web products are outside this repository's scope.

## Agent Workflows

- Application rules: [AGENTS.md](./AGENTS.md)
- Search routing: [code_map.md](./code_map.md)
- Trellis workflow: [.trellis/workflow.md](./.trellis/workflow.md)
- Five-harness startup, ignored-adapter reconstruction, and native evidence limits: [docs/harness-workflows.md](./docs/harness-workflows.md)

`.claude/`, `.codex/`, `.grok/`, `.kimi-code/`, `.omp/`, and `.agents/` are gitignored generated local adapters. They are not the source of truth. Reconstruct them from `docs/harness-workflows.md`. Do not hand-edit those directories.

### Installing Project Skills

Project development skills are pinned in `skills-lock.json`; the repository's own `skills/prompthub/` is installed separately. Restore them into a fresh checkout or worktree with `just skills-install`:

```bash
# Default: install into .agents/skills/ and .claude/skills/ only
just skills-install

# Target one or more other agents (space-separated, comma-separated, or -a/--agent)
just skills-install windsurf
just skills-install claude-code windsurf
just skills-install "claude-code grok"

# Install into .agents/skills/ only, or link to all supported agents
just skills-install universal
just skills-install "*"

# Pass extra skills CLI flags (such as --dry-run, --force, --frozen-lockfile)
just skills-install --dry-run
just skills-install claude-code windsurf --force
```

## License

This project is a rewrite of [legeling/PromptHub](https://github.com/legeling/PromptHub) (AGPL-3.0). If you distribute it, comply with the upstream license terms.
