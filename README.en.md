# PromptHub

[简体中文](README.md) · English

PromptHub is a local-first Rust desktop application. NSH and GPUI Fast render the interface. SQLite stores your prompts and revisions. The desktop and helper call the same core operations.

## Features

### Prompt Management
- Organize prompts in nested folders, apply tags and edit selections in batches.
- Template variables `{{variable}}`, filled in when copying / testing
- Full-text search powered by SQLite FTS5
- Link other prompts with `@@Title` and keep media references in the definition.
- Use Codex to save non-private prompts, search, read by ID, or append, replace and clear tags on one record with the desktop open, in the tray or fully exited. [Skill installation and usage](skills/prompthub/README.md)

### Version Control
- Compare saved revisions or restore one as a new revision without losing earlier history.

### AI Testing
- Run saved revisions with Local echo or an OpenAI-compatible endpoint.
- Stream a response, cancel a run or inspect its recorded inputs and output.
- Compare revisions and profiles across test cases, review results and move baseline or candidate labels.

### Data, Sync & Backup
- Local-first: data stays on your machine by default
- Open Data & Backups to preview portable `.prompthub` imports, export bundles, manage backups or change the data directory. Check each preview separately before confirming.
- Export a selected scope as a ZIP.
- WebDAV and S3 connection tests do not schedule background sync.

### Privacy & Security
- Master-password protection with AES-256-GCM encryption (scrypt-derived key)
- Private prompts stay out of keyword results and the helper, even when unlocked.
- Cross-platform offline operation: Windows / macOS / Linux

### System Integration & i18n
- Global shortcuts, auto-launch, system notifications, tray
- Unmanaged builds have no trusted update source.
- 7 UI languages: Simplified Chinese, Traditional Chinese, English, Japanese, German, Spanish, French

## Build and run

Use rustup, just and Python 3.12+ with SQLite FTS5 from the repository root. The workspace pins Rust 1.100.1 in `rust-toolchain.toml`. Leave `RUSTUP_TOOLCHAIN` unset. Windows requires the x64 MSVC toolchain and Windows SDK. There is no frontend dependency installation.

| Command | Purpose |
| --- | --- |
| `just help` | List commands. |
| `just dev` | Build Release and open the installed library. |
| `just build` | Build the desktop and matching helper under `target/release/`. |
| `just install [OUTPUT]` | Without `OUTPUT`, install or replace the local PromptHub desktop, helper and launcher (Windows user install or `%LOCALAPPDATA%\PromptHub`; macOS `PromptHub.app`). Pass `OUTPUT` to export an isolated copy under `<OUTPUT>/bin/` without touching the local installation. |
| `just fmt` | Format all Rust packages. |
| `just check` | Check release dependencies, instructions, formatting and Clippy. |
| `just test` | Run core, helper, desktop and package verifier Rust tests. |
| `just ci` | Run checks, tests, timezone and process regressions, packaging tool tests and the Release build. |

**`just dev` can write to the installed database and upgrade its schema after a required safety backup.** The application ID remains `com.prompthub.desktop`. After taking ownership, the desktop reads `data/data-path.json` under the platform app data root. Only an absent pointer selects `data/prompthub.db`. Invalid pointers and missing, corrupt or unwritable databases fail without switching directories or creating a replacement. If the owner is already running, the launcher activates it. Quit it fully, including its tray process, to switch builds.

For a first launch, run `target/release/prompthub-native` (add `.exe` on Windows) without arguments. Ordinary startup may initialize an absent default library when there is no pointer. Tests use a prepared absolute `PROMPTHUB_TEST_APP_DATA_ROOT`. The dev recipe rejects that override and removes the test installation override. Never use it for isolated checks.

## Working with the desktop

The library supports paged search, list and grid views, favorites and batch editing. Folders and tags scroll separately from the main navigation. Back restores your place in the library unless you changed views, lost access or the prompt disappeared.

Use List to scan titles, summaries and usage counts. Choose Updated, Created, Title or Uses to sort in either view. Choose the same heading again to reverse the direction. Check Multi-select beside List and Grid to select multiple prompts. At larger text sizes, hover over a batch command for its name.

Select this page adds to earlier choices. Check the total and off-page counts before confirming. Sorting, refreshing and changing views keep your choices. A different search or filter clears them with a notice. Recent clears them only if it removes a filter.

Use Grid to compare descriptions in up to four columns. Prompts without a description show their available type, update date and tags. Zooming or resizing the window changes how many cards fit across the pane. The count and actions stay at the bottom of each card.

Drag the divider to resize navigation across the library, Dashboard and Settings. Press Escape to cancel a drag. Tab to the divider and use Left or Right to adjust it. Home or a double-click restores the default width. The desktop remembers one width locally across restarts. At 760 logical pixels or narrower, navigation switches to icons and restores your choice when space permits.

Refresh beside search reloads the current page. Back beside the destination title restores your library visit. To exit even when closing the window normally minimizes it, use Quit PromptHub under General & System → Window behavior.

Dashboard separates lifetime totals from local-day activity. Open Commands from the rail or press Ctrl+K (Command+K on macOS) to find a prompt across filters, run an action or edit session shortcuts. Closing a result returns to Commands. Escape unwinds the current input before returning to the previous page.

Click a row or card once to open Content, or navigate with the arrow keys and press Enter. Check usage, update time and revision in Metadata. Locked prompts open read-only Info and keep Copy disabled until you unlock. In Multi-select, click the body or its check, or press Enter or Space, to toggle membership instead. Favorite and Copy leave membership unchanged.

Switch editor tabs with the arrow keys without losing the draft. History compares saved revisions and asks before restoring one. Playground runs a saved version, not your unsaved edits. Choose Local echo to try it without a network request or API key.

Settings opens at General & System. Find language, Auto-save, window behavior, system tools, updates and offline licenses here. Saving a startup preference does not register the app with the OS. Groups stack when the detail pane is narrow.

Press Ctrl+F in Settings to search all destinations in the current language. Use the arrow keys and Enter to go to a control. Search looks at public labels and descriptions, not your values. If a setting is unavailable, the result explains what it needs without changing anything. Escape clears the search before returning to the library.

On eligible Windows 11 systems, Native Glass lets you choose system Acrylic (default), Mica, Mica Alt or Solid behind navigation and the reading pane. Unsupported systems hide the backdrop picker and keep your saved choice. Check Appearance for the effective material and restrictions. Inactive windows, high contrast, disabled effects and unsupported systems use solid surfaces.

On active Windows 11 build 22621 or later, the top dialog can blur the workbench beneath it. Commands uses the regular Settings surface. Text fields and covered dialogs stay solid. Turning off transparency or advanced effects, enabling high contrast or leaving the window switches to a solid panel. Other platforms use solid panels. See the [Windows renderer patch and license](native/vendor/README.md).

The native desktop supports seven languages. System controls depend on your platform. There is no Rules workspace or separate media browser.

## Workspace and distribution

- [native/](native/): UI, localizations, operating system integration and signed update verification.
- [crates/core/](crates/core/): typed operations, storage, privacy, network policy, ownership and helper protocol.
- [crates/helper/](crates/helper/): the version-matched local executable. It uses IPC with the desktop open or hidden, and claims an initialized library exclusively when the desktop is closed.
- [skills/prompthub/](skills/prompthub/): the Skill, launcher, examples and acceptance records.

Use `just package-windows OUTPUT`, `just package-macos OUTPUT` or `just package-linux OUTPUT RUNTIME`. See [requirements and acceptance procedures](native/README.md#platform-packages). Package creation and CI do not qualify an installation, update or release. [Historical observations](docs/history/evidence/index.json) apply only to the builds tested.

Pull requests targeting main or dev run `just ci` on Windows and validate workflow definitions separately. The scheduled security audit scans the root Cargo.lock. See the [code map](code_map.md), [agent workflows](docs/harness-workflows.md) and [renderer patch and license](native/vendor/README.md).

## License

This project is a rewrite of [legeling/PromptHub](https://github.com/legeling/PromptHub) (AGPL-3.0). If you distribute it, comply with the upstream license terms.
