# T03 fontdb maintenance migration

Date: 2026-09-30 (America/Chicago). The coordinator approved the exact five-file
plan under the user's further-repair authorization. This migration addresses
dependency maintenance. It does not establish a parser security repair.

## Scope and dependency result

The following paths are relative to the PromptHub repository root.

| File | Change |
| --- | --- |
| `src-tauri/Cargo.toml` | Change only the fontdb requirement from `0.23` to `0.24` relative to this increment's baseline. |
| `src-tauri/Cargo.lock` | Cargo updates fontdb 0.23.0 to 0.24.0 and removes ttf-parser 0.25.1, core_maths 0.1.1, and libm 0.2.16. |
| `src-tauri/tests/fontdb_compatibility.rs` | Add three deterministic compatibility and malformed-input tests. |
| `src-tauri/tests/fixtures/fonts/Tuffy.ttf` | Add the unchanged upstream font fixture. |
| `src-tauri/tests/fixtures/fonts/LICENSE.txt` | Preserve the complete upstream font license. |

`fontdb-maintenance/graph-delta.json` compares every package against the saved
pre-increment lockfile. No other package entry or lock metadata changed. The
remaining fontdb dependencies and default features are unchanged. Earlier npm,
Cargo, and rusty-s3 repairs remain present. Cargo generated the lockfile; no
lock entry was edited by hand.

The product call site remains
`src-tauri/src/services/settings.rs::list_system_fonts`. No service, command,
public interface, MSRV, user-data path, or permission rule changed in this
increment. T05 owns `src-tauri/src/commands/settings.rs` and other concurrent
backend edits. Neither settings source file was edited by this increment.

## Upstream review and residual parser risk

fontdb 0.24.0 was released on 2026-07-29 with declared MSRV 1.71. The reviewed
upstream repository is active and not archived. The used `Database::new`,
`load_system_fonts`, `faces`, and `FaceInfo::families` APIs remain compatible.
The full published-package diff and upstream commit list were reviewed before
approval. Product changes add a minimal internal parser and iOS path support;
the Windows enumeration logic is unchanged.

Upstream commit `aaf5220300454ce30d07fb88d9722927521b7799` inlines a minimal
subset of **ttf-parser 0.25.1**. The subset contains table records, name parsing,
and parts of OS/2 parsing. The retained name, language, parser, and OS/2 code
primarily removes unused functionality and adjusts module imports. The public
fontdb source continues to use the same font-metadata parsing path.

The current registry still ends at ttf-parser 0.25.1. RUSTSEC-2026-0192 remains
an unmaintained-package advisory with no patched range. The referenced issue
reports a suspected algorithmic-complexity problem. On 2026-08-06 a maintainer
offered to receive details, but the public discussion does not contain enough
information to identify the affected parsing path. No public reproducer was
available in the reviewed issue. Removing the external package changes the
audit graph; the ttf-parser code lineage remains inside fontdb. These tests
cannot establish that the unpublished issue is fixed or unreachable.

Source URLs, archive hashes, compared files, commit metadata, and parser subset
differences are in `fontdb-maintenance/source-review.json`. The advisory and
issue comments are retained beside that file.

## Fixture provenance

Source archive: `https://static.crates.io/crates/fontdb/fontdb-0.24.0.crate`.
Archive SHA-256 matches the crates.io index:
`2660c5e9157bf76d2db1294e4a9feba604ef610819a3b591088d0d8392a3290f`.

| Archive member | Bytes | SHA-256 |
| --- | --- | --- |
| `fontdb-0.24.0/tests/fonts/Tuffy.ttf` | 172324 | `b97cd5005278b24aabb69b8b6ead98860955599558f6e8119483b575a5fdce98` |
| `fontdb-0.24.0/tests/fonts/LICENSE.txt` | 404 | `b84fdd2c3da5db56385cdbb639795e90aa3e035c53bc3591135f18df3331451f` |

Both members are byte-identical in fontdb 0.23.0 and 0.24.0. The font license
dedicates the font to the public domain worldwide, with unrestricted permission
as a fallback. The preserved license names the copyright holders. The font's
license is separate from fontdb's MIT code license. Extraction verified both
sizes and hashes before writing the files. No runtime download is required.

## Verification

Commands ran from the repository root through the coordinator's supported
recorder. Rustup used the isolated Rust 1.88.0 installation with automatic
installation disabled and the shared isolated Rust 1.88 target directory.
The local receipts are in `fontdb-maintenance/`. The original recorder receipts
remain in the parent task's `execution/fontdb-maintenance-*` files.

| Check | Result | Local receipt |
| --- | --- | --- |
| `cargo update --manifest-path src-tauri/Cargo.toml -p fontdb --precise 0.24.0` | PASS, exit 0; only the approved graph delta | `lock-update.json`, `lock-update.log`, `graph-delta.json` |
| `rustfmt --edition 2021 --check src-tauri/tests/fontdb_compatibility.rs` | PASS, exit 0 | `rustfmt.json`, `rustfmt.log` |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml --test fontdb_compatibility` | PASS, 3 passed, 0 failed | `integration.json`, `integration.log` |
| Exact `services::settings::tests::list_system_fonts_is_sorted_and_deduplicated` library test | PASS, 1 passed, 0 failed | `system-font-test.json`, `system-font-test.log` |
| `cargo clippy --locked --manifest-path src-tauri/Cargo.toml --test fontdb_compatibility -- -D warnings` | Initial FAIL, Cargo exit 101; concurrent T05 product warnings blocked library compilation | `clippy.json`, `clippy.log` |
| Exact Clippy command after the T05 owner repaired both warnings | PASS, exit 0 | `clippy-02.json`, `clippy-02.log` |
| `cargo audit --file src-tauri/Cargo.lock --json` | PASS, exit 0; 0 vulnerabilities and 7 warnings | `cargo-audit.json`, `cargo-audit.log`, `cargo-audit-summary.json` |

The three fixture tests assert a nonempty single-face load with exact first
family `Tuffy`, a second load that leaves duplicate faces available, and the
used family-enumeration/sort/dedup chain returning exactly `[Tuffy]`. Separate
tests reject invalid bytes and a valid SFNT header with missing table records.
The existing system-font test checks sorting and deduplication but allows an
empty result. Its PASS does not replace the deterministic fixture assertions.

The initial integration compile recorded an unused `data_path` import in
`src-tauri/src/commands/sync.rs`. The initial Clippy attempt also reported a
nonminimal boolean expression in `src-tauri/src/state.rs`. Those files belong
to T05. The coordinator received the exact diagnostics. No lint suppression or
out-of-scope repair was made here. The first receipts remain preserved.
After the T05 owner repaired both warnings, the same focused Clippy command
passed with `-D warnings`. No fontdb file changed between those attempts.

Full `just fmt-check`, `just clippy`, `just test-rust`, and supported `just ci`
remain coordinator gates after final source review. This increment did not
launch the native app, inspect user data, contact a provider, sign an updater,
or run hosted CI.

## Remaining audit warnings

The advisory database is unchanged from the earlier audit:
`9b3a3b73a7f42606494c943e95f8196e9994df46`, containing 1277 advisories.
The full unfiltered JSON audit is retained. No exception or suppression was
added. The new totals are **0 vulnerabilities, 6 unmaintained warnings, and
1 unsound warning**. The earlier eight-warning receipt remains intact.

| Package | Advisory | Current disposition |
| --- | --- | --- |
| proc-macro-error 1.0.4 | RUSTSEC-2024-0370 | Open GTK macro dependency migration. gtk3-macros 0.18.2 retains the dependency. The reviewed 0.19.0 line removes it but requires Rust 1.92. |
| unic-char-property 0.9.0 | RUSTSEC-2025-0081 | Open urlpattern/Tauri migration described below. |
| unic-char-range 0.9.0 | RUSTSEC-2025-0075 | Same urlpattern/Tauri constraint. |
| unic-common 0.9.0 | RUSTSEC-2025-0080 | Same urlpattern/Tauri constraint. |
| unic-ucd-ident 0.9.0 | RUSTSEC-2025-0100 | Same urlpattern/Tauri constraint. |
| unic-ucd-version 0.9.0 | RUSTSEC-2025-0098 | Same urlpattern/Tauri constraint. |
| glib 0.18.5 | RUSTSEC-2024-0429 | Open GTK safety risk. The patched floor is 0.20; current GTK requires glib 0.18. The reviewed GTK 0.19.0 route requires Rust 1.92 and glib 0.22. |

tauri-utils 2.9.2 and 2.9.3 retain urlpattern 0.3. The reviewed 2.10.0 release
uses urlpattern 0.6 but requires Rust 1.90. Tauri 2.12.0 also raises its MSRV to
1.90 and retains GTK 0.18. Those upgrades exceed the approved Rust 1.88 floor
or the current parent's dependency contract. Registry records are in
`fontdb-maintenance/remaining-warning-upstream-constraints.json`.

The prior target-specific inverse trees remain applicable to the unchanged
GTK and UNIC dependencies. glib/proc-macro-error are absent from the inspected
Windows graph but remain in the all-target graph. Their absence on Windows
does not close other-platform risks. The dependency maintainer retains these
warnings for the next dependency review and before adding a supported platform.

## Harness applicability and handoff

The dependency contract and evidence boundaries apply equally to Claude Code,
Codex, Grok Build, Kimi Code, and OMP. A strong reviewer approves version, MSRV,
parser-lineage, and residual-risk decisions. A lower-cost model can execute the
fixed five-file plan and collect the named receipts after that approval. A
passing package audit cannot establish parser safety or native font discovery.

No commit, archive, task-lifecycle update, or index write was performed. The
coordinator owns final review, complete CI, and any separately authorized
delivery actions.
