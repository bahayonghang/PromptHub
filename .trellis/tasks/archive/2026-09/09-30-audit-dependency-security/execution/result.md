# T03 dependency remediation result

The approved follow-up [fontdb maintenance migration](./fontdb-maintenance.md)
supersedes the eight-warning count below with seven warnings. The original
audit receipts and first-stage findings below remain historical evidence.

Reviewed on 2026-09-30 (America/Chicago). Dependency changes and audit checks
are complete. Compilation, affected behavior tests, and the supported-toolchain
full gate remain pending with the main session. This report does not close
T03-AC3 or native-platform acceptance.

## Scope and authorization

The user approved the parent staged plan. The main session then reviewed and
approved the exact compatible version list, its minimum required companions,
and disabling unused `rusty-s3` response parsers. No advisory exception, MSRV
change, project API change, or semver override was approved or added.

Changed product files:

- `package-lock.json`: 16 reviewed development-package entries changed.
- `src-tauri/Cargo.toml`: keep `rusty-s3` version `0.9` and set
  `default-features = false`, with a comment explaining signing-only use.
- `src-tauri/Cargo.lock`: the reviewed Cargo updates and parser dependency
  removals.

`package.json` is byte-identical to the initial file. Node `^22`, Rust `1.88`,
Tauri `2.11.2`, `notify-rust 4.17.0`, and `rusty-s3 0.9.1` remain unchanged.
No source service, frontend behavior, credentials, or real application data was
modified by this task.

## Exact updates

| npm package | Before | After | Reason |
| --- | --- | --- | --- |
| `vitest` | 4.1.7 | 4.1.11 | GHSA-82fw-gwwq-j7x9 |
| `@vitest/expect`, `mocker`, `pretty-format`, `runner`, `snapshot`, `spy`, `utils` | 4.1.7 | 4.1.11 | Exact versioned Vitest companions; mocker carries the same advisory |
| `baseline-browser-mapping` | 2.10.32 | 2.11.0 | GHSA-w5vr-8v7q-w6rv |
| `browserslist` | 4.28.2 | 4.28.7 | GHSA-c83g-rgw3-j3cx and GHSA-73wf-gq98-2v4g |
| `nanoid` | 3.3.12 | 3.3.18 | GHSA-28wg-ghj8-5hjv and GHSA-2v37-7h3g-55p8 |
| `postcss` | 8.5.15 | 8.5.23 | GHSA-fxqj-rqcc-2cmp and GHSA-r28c-9q8g-f849 |
| `postcss-selector-parser` | 6.1.2 | 6.1.3 | GHSA-w9m9-85wc-3x92 |
| `caniuse-lite` | 1.0.30001793 | 1.0.30001806 | Minimum required by selected Browserslist |
| `node-releases` | 2.0.46 | 2.0.51 | Minimum required by selected Browserslist |
| `electron-to-chromium` | 1.5.364 | 1.5.393 | Minimum required by selected Browserslist |

All seven originally flagged npm packages were development dependencies. The
audit demonstrates dependency findings; no exploitable production application
path was established.

| Cargo package | Before | After | Reason |
| --- | --- | --- | --- |
| `rustls` | 0.23.40 | 0.23.45 | RUSTSEC-2026-0285 |
| `rustls-webpki` | 0.103.13 | 0.103.14 | Minimum required by selected rustls |
| `quinn-proto` | 0.11.14 | 0.11.15 | RUSTSEC-2026-0185 |
| `anyhow` | 1.0.102 | 1.0.103 | RUSTSEC-2026-0190, unsound warning |
| `event-listener` | 5.4.1 | 5.4.2 | RUSTSEC-2026-0221, unsound warning |
| `memmap2` | 0.9.10 | 0.9.11 | RUSTSEC-2026-0186, unsound warning |
| `chacha20` | 0.10.0 | 0.10.2 | Replace yanked release; 0.10.1 is also yanked |
| `tauri-winrt-notification` | 0.7.2 | 0.7.3 | Removes quick-xml 0.37.5 dependency |
| `plist` | 1.9.0 | 1.10.0 | Changes its parser requirement to quick-xml 0.41 |
| `quick-xml` | 0.37.5 and 0.39.4 | 0.41.0 only | RUSTSEC-2026-0194 and RUSTSEC-2026-0195 |

Disabling the unused S3 parsers also removes `md-5 0.11.0`; the unrelated
`md-5 0.10.6` dependency remains. All selected Cargo releases declare a Rust
version at or below 1.88. Registry metadata is evidence of declared MSRV; the
supported Rust build remains a separate gate.

## quick-xml ownership and S3 feature decision

The original inverse trees identify three owners:

1. `tauri-plugin-notification -> notify-rust 4.17.0 ->
   tauri-winrt-notification 0.7.2 -> quick-xml 0.37.5`. The compatible
   `tauri-winrt-notification 0.7.3` release removes that parser.
2. Tauri build/runtime utilities use `plist 1.9.0 -> quick-xml 0.39.4`.
   `plist 1.10.0` retains MSRV 1.88 and selects `quick-xml ^0.41.0`.
3. `rusty-s3 0.9.1` enabled quick-xml 0.39 through its default `full` feature.
   `sync.rs` only uses `Bucket`, `Credentials`, `S3Action`, `UrlStyle`, and the
   `head_bucket`, `head_object`, `get_object`, and `put_object` signing methods.
   The published 0.9.1 source exposes those methods without `full`.

The selected manifest change disables unused XML response parsing and retains
the same signing implementation. `after-s3-features.log` confirms `full` is
absent. `after-tree-quick-xml-all.log` shows only version 0.41.0 through plist.
No patched crate is substituted outside a parent's declared version range.

`rustls` is in the active Windows HTTP/update graph. The inspected Windows
inverse tree for `quinn-proto` has no active parent; its lockfile finding was
still patched. These observations do not establish native behavior or prove
reachability of a specific attack.

## Informational warning dispositions

The audit still reports seven unmaintained packages and one unsound package.
The following entries are open maintenance risks. No entry is an approved
exception, suppression, or claim of safety. The owning project role is the
PromptHub maintainer responsible for the named dependency. Review date for all
entries: 2026-09-30. Recheck at the next dependency review and before adding a
new supported platform.

| Package / advisory | Target and dependency owner | Disposition |
| --- | --- | --- |
| `proc-macro-error 1.0.4` / RUSTSEC-2024-0370 | GTK build macros (`glib-macros`, `gtk3-macros`); absent from inspected Windows graph | Open upstream GTK migration. No maintained compatible release is listed. Keep warning visible; review a maintained macro path with the GTK owner. |
| `ttf-parser 0.25.1` / RUSTSEC-2026-0192 | `fontdb 0.23.0`; system-font parsing, including Windows | Open font dependency migration. A change to the next fontdb line requires separate API and font-enumeration regression review. No API change is included here. |
| `unic-char-property 0.9.0` / RUSTSEC-2025-0081 | `urlpattern 0.3.0 -> tauri-utils`; build/runtime utility graph | Open upstream urlpattern migration. Keep warning visible and review a compatible Tauri upgrade when its urlpattern owner changes. |
| `unic-char-range 0.9.0` / RUSTSEC-2025-0075 | Same urlpattern/Tauri graph | Same upstream migration; no blanket ignore. |
| `unic-common 0.9.0` / RUSTSEC-2025-0080 | Same urlpattern/Tauri graph | Same upstream migration; no blanket ignore. |
| `unic-ucd-ident 0.9.0` / RUSTSEC-2025-0100 | Same urlpattern/Tauri graph | Same upstream migration; no blanket ignore. |
| `unic-ucd-version 0.9.0` / RUSTSEC-2025-0098 | Same urlpattern/Tauri graph | Same upstream migration; no blanket ignore. |
| `glib 0.18.5` / RUSTSEC-2024-0429 | GTK/Tauri graph; absent from inspected Windows graph | Open non-Windows safety risk. Advisory fix begins at 0.20 and exceeds the current GTK 0.18 contract. Require upstream migration review and native platform checks; Windows absence does not close other targets. |

The original warnings for anyhow, event-listener, and memmap2 are resolved by
the listed patches. The chacha20 yanked-package warning is resolved by 0.10.2.
See `cargo-before.json`, `cargo-after.json`, and the retained all-target and
Windows inverse trees for each disposition.

## Verification and receipts

| Check | Result | Receipt |
| --- | --- | --- |
| Before `npm audit --json` | FAIL, exit 1; 7 affected packages | `npm-before.json`, `.result.json`, `.stderr.log` |
| After `npm audit --json` | PASS, exit 0; 0 vulnerabilities | `npm-after.json`, `.result.json`, `.stderr.log` |
| Before `cargo audit --file src-tauri/Cargo.lock --json` | FAIL, exit 1; 6 vulnerable package/advisory pairs | `cargo-before.json`, `.result.json`, `.stderr.log` |
| After the same Cargo audit | PASS, exit 0; 0 vulnerabilities, 8 informational warnings | `cargo-after.json`, `.result.json`, `.stderr.log` |
| Locked all-target and Windows inverse trees | PASS, exit 0 | `tree-*`, `after-tree-*`, `after-s3-features*` |
| Scoped `git diff --check` | PASS, exit 0 | `diff-check.log`, `diff-check.result.json` |
| Node 22 npm installation and frontend checks | PENDING main session | Main owns the supported runtime and installation |
| Rust compilation, sync/network/evaluation/notification/updater behavior | PENDING main session | Full supported `just ci` plus relevant native limits |

The before and after Cargo audits used advisory database revision
`9b3a3b73a7f42606494c943e95f8196e9994df46` (1,277 advisories). No ignore list or
severity filter was used. The all-target dependency inspection downloaded
previously uncached public crate sources and completed; it performed no target
compilation.

`update_npm_lock.py` used npm in an evidence-only candidate directory to resolve
the exact targets, restored the unchanged original root manifest there, and
asked npm to regenerate root lock metadata. The resulting graph was checked
against the 16 approved entries before copying the npm-generated lockfile into
the repository. No lockfile entries were edited by hand. The actual root
manifest was never changed. Cargo generated every Cargo.lock change through
the logged `cargo update -p ... --precise ...` commands.

Registry metadata, source snapshots, command strings, exit codes, and exact
version differences are stored in `registry/`, `npm-candidate-diff.json`,
`cargo-version-diff.json`, and the individual command receipts.
`registry/approved-cargo-companions.json` records the approved non-yanked
chacha20 0.10.2; the initial exploratory summary also records the rejected,
yanked 0.10.1 candidate. `environment.json` records final file hashes.

The main session now owns supported Node 22.23.3 / Rust 1.88.0 acceptance.
This agent did not run a new compile, claim supported acceptance, sign an
updater, contact an AI provider, or test operating-system notifications.
No commit or archive was performed.
