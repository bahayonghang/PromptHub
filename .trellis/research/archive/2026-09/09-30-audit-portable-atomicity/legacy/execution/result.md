# T04 portable import execution result

Date: 2026-09-30 (America/Chicago).
Status: implementation and local focused checks passed. Parent strong review, specification writeback, and the final supported-toolchain aggregate gate remain pending.

## Owned changes

Only `src-tauri/src/services/portable.rs` and this execution directory changed in this delegation. The original source had no tracked diff. `portable.rs.before` and `baseline-status.txt` preserve the starting state; `implementation.diff` records the implementation and tests. Other agents' files and pre-existing Trellis changes were preserved.

The public `import_bundle` signature, wire types, error codes, database schema, validation, backup, and conflict policies remain unchanged. The function now delegates to a private import helper with a private media tracker.

## Behavior and ownership

1. Parse and validate the bundle, private key, type definitions, and existing media. Create the existing safety backup.
2. Stage all payloads in a unique `.prompthub-import-<UUID>` directory under the destination media root. The staging directory therefore uses the destination filesystem.
3. Create every staged or destination file with `create_new`. Register the new path immediately after creation and before a fallible write or copy. Record newly created directories separately.
4. Apply database changes within the existing SQLite transaction. Install staged payloads while that transaction remains pending. If a destination already exists, compare the bytes and preserve the existing file.
5. Commit SQLite only after all media installation succeeds. Keep installed files after a successful commit and remove temporary staging artifacts.
6. On staging, installation, or commit failure, the SQLite transaction rolls back through its existing RAII behavior. The media tracker removes only this import's created artifacts, in reverse creation order. Directory cleanup uses non-recursive removal.
7. If cleanup fails, retain the original import or commit error and emit a warning with the exact remaining path and cleanup error. The tracker never reports a failed deletion as successful.

The private `ImportMediaIo` boundary permits deterministic staged-write, destination-copy, unlink, and warning-sink tests. The production implementation delegates to the filesystem and existing logger. No public test controls or new dependency were added.

## Regression evidence

The retained red run used `portable.regression-before-fix.rs`: the original service plus the new ancestor/later-collision regression. The test called the real service API with a regular file at `blocked`, then attempted to import `blocked/image.png`. The service returned `IO`, but the database snapshot contained additional prompt, revision, reference, folder, and type-definition rows. The regression failed at the database equality assertion.

The red command temporarily used only the owned source file. A `finally` block restored the fixed source bytes before the green run. The T03 dependency owner reserved the Rust build slot; no other build ran during the source swap.

The five new test methods cover:

| Test | Deterministic case and assertions |
| --- | --- |
| `import_ancestor_and_later_media_collisions_preserve_all_state` | First-file ancestor collision and a collision after a complete new file, each under skip/duplicate/replace: 6 cases. Exact snapshots preserve prompts, revisions, references, folders, definitions, existing file bytes, and directory layout. |
| `import_partial_staging_write_removes_partial_file` | The second staged write creates partial bytes and returns an error. No database changes, installed files, partial stage, or staging directory remains. |
| `import_partial_install_rolls_back_rows_and_new_files` | The first destination copy completes; the second writes partial bytes and fails. Both new files and their new directory are removed; database and original media snapshots match. |
| `import_deferred_commit_failure_rolls_back_installed_media` | A test-only deferred SQLite foreign-key constraint fails at the real commit after two installs. Imported rows, trigger rows, installed media, and staging are removed; the connection returns to autocommit. |
| `import_cleanup_failure_preserves_original_error_and_logs_exact_residue` | Injected unlink failure after either an installation error or a commit error: 2 cases. The database rolls back, all other new artifacts are removed, existing media survives, the original error remains, and the captured warning identifies the exact residual file. |

Warning assertions exercise the same formatted message through the injected warning sink. They do not open a native application's rolling log file. Existing logger tests remain separate.

All 17 pre-existing portable tests also pass, including success, duplicate/replace/skip references, custom definitions, private-key validation, archive limits, and invalid media cases.

## Commands and results

| Command | Result | Receipt |
| --- | --- | --- |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib services::portable::tests::import_ancestor_and_later_media_collisions_preserve_all_state` on the retained pre-fix source | Exit 101; 1 test failed at the intended state-preservation assertion | `atomicity-red.txt` |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml services::portable::tests` on the fix | Exit 0; 22 passed, 0 failed | `portable-green-first.txt` |
| `just fmt-check` | Exit 0 | `fmt-check.txt` |
| `just clippy` | Exit 0; all targets, warnings denied | `clippy-first.txt` |
| `git diff --check -- src-tauri/src/services/portable.rs` | Exit 0 | `diff-check.txt` |

The local toolchain is Rust/Cargo 1.98.0. T03 had finished its dependency changes before these checks. `verification-metadata.txt` records the exact source, Cargo.toml, and Cargo.lock SHA256 values. The focused command compiled other test binaries but filtered their tests; the command is not a full Rust-suite result. A cache-store warning in Clippy did not fail the compiler check.

## Remaining boundaries and handoff

- The parent owns the final `just ci` / `just test-rust` result, required supported-toolchain validation, strong review, and portable-spec writeback. No aggregate result is claimed here.
- T08 owns isolated native export/preview/import and native failure smoke. No live desktop, provider, credential, user database, or user media path was used.
- These guarantees cover returned errors. A process crash, power loss, or panic requires a separate durable recovery design.
- A real unlink failure can leave the precisely logged new artifact. Successful imports can also leave temporary staging residue if cleanup fails; the committed import stays successful and the logger reports that residue.
- No commit, archive, installation, trust change, or schema migration ran. The Rust build slot was released to the parent after focused tests and Clippy.
