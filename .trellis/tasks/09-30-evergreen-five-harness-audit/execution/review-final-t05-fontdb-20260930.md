# Final independent review: T05 and fontdb maintenance

Date: 2026-09-30. Reviewer: /root/check_repairs (trellis-check). Repository
baseline: bf3946cfa4de5fd6b0d7130be724f6dda3e49fb6. The review uses the approved
T05 PRD, scope amendment, 128-handler inventory, and parent approval record.
The implementation owner transferred source ownership before the final review.

## Decision

No unresolved product-code defect was found in the approved local repair scope.
The two preliminary T05 findings are fixed. The reviewer added one required
failure-path regression and corrected the shared specification's error matrix.
No production logic, public interface, schema, dependency, or acceptance
threshold changed in this final reviewer increment.

The frozen product source passed the coordinator's complete supported `just ci`
at 10:02:36 UTC on 2026-09-30. The earlier 555-test Rust result predates T05 and
fontdb maintenance; the final 586-test result is the applicable aggregate gate.

## Findings (fixed)

### F1: Selection could publish an unwritable database

- Files: src-tauri/src/services/data_path.rs:302 and :711.
- Issue: the preliminary implementation only checked SQLite identity, version
  and integrity through a read-only connection. An unwritable target could
  become the selected path before startup rejected that path.
- Fix by the implementation owner: validate the existing database's write-open
  capability without changing its bytes; probe the directory with a unique
  create-new file. Check usability at bootstrap, after exclusive admission for
  switch, and immediately before pointer publication.
- Review: the call order now keeps the probe after command drain and before
  publication. The Windows readonly database regression asserts the IO error,
  unchanged target contents and exact prior pointer bytes. The target identity
  checks still use SQLite read-only flags and do not initialize a missing DB.
- Evidence: services::data_path::tests::readonly_selected_database_is_rejected_before_pointer_publication;
  t05-data-path-02.json/log, 47 passed.

### F2: In-place replacement omitted pending restart status

- Files: src-tauri/src/commands/data_path.rs:49 and src-tauri/src/commands/sync.rs.
- Issue: path equality made data.getStatus report restartRequired=false after
  successful in-place restore/recovery had entered PendingRestart.
- Fix by the implementation owner: the command status helper also observes
  AccessPhase::PendingRestart. Existing wire fields remain unchanged.
- Review: both real command helpers for backup restore and recovery now assert
  restartRequired=true, read-only availability and blocked mutation access.
- Evidence: recovery_reopens_only_readonly_connections_and_preserves_default_pointer;
  backup_restore_unloads_pool_and_restores; t05-commands-03.json/log, 31 passed.

### F3: Missing post-replacement pool failure regression

- File: src-tauri/src/commands/data_path.rs:424.
- Issue: the approved failure matrix required evidence that an error while
  reopening restored data cannot resume writes. Existing tests covered failed
  rollback and successful reopen, but did not exercise the reopen error branch.
- Reviewer fix: add replacement_pool_reopen_failure_keeps_data_and_admission_closed.
  The test performs a real replacement, then injects failure in pool installation
  by poisoning the pool mutex. The restored database remains valid. Assertions
  cover the original INTERNAL error, FailedClosed, readiness=false, rejection of
  reads and writes, exact pointer preservation and retained replacement content.
- Evidence: review-t05-reopen-rustfmt-01.json/log and
  review-t05-reopen-test-01.json/log. Rust 1.88, locked graph: 1 passed, 0 failed.
  This test does not simulate a native external-process file lock.

### F4: Specification overgeneralized the IO classification

- File: .trellis/spec/cross-layer/data-path-startup.md, Validation & Error Matrix.
- Issue: the previous row classified every unusable selected database as IO,
  although database read/identity/version/integrity checks return VALIDATION.
- Reviewer fix: distinguish pointer read, database write-access and directory
  probe IO failures from database validation failures. Product errors did not
  change. The specification applies to all five harnesses.

The earlier OMP/Grok wording and instruction path corrections remain recorded
in strong-review.md. No additional changes to those settled files were needed.

## T05 acceptance review

| Clause | Source mechanism and verified evidence | Review result |
| --- | --- | --- |
| AC1: no-config default | resolve_startup_paths uses default roots only when the pointer is absent. run_startup initializes the default database. Existing base-startup tests and new selection regressions cover the branch. | Pass at source/synthetic boundary |
| AC2: selected database after restart | state_from_base resolves the stable pointer before initialize_storage. restart_uses_last_selection_and_keeps_sibling_roots performs real temporary SQLite startup, migration and restart. Matching active selection clears path-based pending status. | Pass at source/synthetic boundary |
| AC3: repeated changes | bootstrap_config_path remains base/data/data-path.json. Repeated startup and pointer-replacement tests cover two destinations and return-to-default via overwrite and migrate. A copied foreign pointer never replaces authority. | Pass at source/synthetic boundary |
| AC4: fail before readiness | Invalid JSON, unavailable path, unreadable pointer, missing/foreign/corrupt/future DB and readonly selected DB fail validation before initialization/publication. Startup preserves its structured error and does not create a fallback DB. | Pass at source/synthetic boundary |
| AC5: consistent roots and status | Startup storage, AppState paths, window runtime-path reporting and status use the same selected data path. Fixed media/rule/backup/log roots remain under the platform base. Pending in-place status is covered by F2. | Pass at source/synthetic boundary |
| AC6: full writer ownership | The final registry has the same 128 handlers as HEAD. The inventory covers exactly that set. DB wrappers, filesystem leases, async pool owners, cancellation cleanup and the shared exclusive owner cover the inventoried content operations. | Pass in source review |
| AC7: accepted writes included | The barrier-controlled WAL test blocks handoff until an accepted transaction commits, checks the target's final row, and rejects later writes. Six async cases cover run/matrix/retry with success and cancellation while no pool connection is checked out. Filesystem completion also drains before copying. | Pass in deterministic synthetic tests |
| AC8: failures preserve or close | Snapshot/promoted/publish faults compare exact source and prior-target bytes, including pointer bytes. Publication failure restores command admission. Failed rollback retains recovery locations and closes admission. F3 adds the post-replacement pool failure branch. | Pass at source/synthetic boundary and final aggregate gate |

## Scope-amendment clauses

1. **Atomic admission:** AppState::admit and begin_handoff share the admission
   mutex. Quiescing blocks new reads/writes; accepted operations keep their
   leases. CommandConnection closes its connection before its lease, and
   AsyncContext drops its pool owner before its lease.
2. **Bounded drain:** commands invoke the 30-second wait in spawn_blocking.
   Condvar waiting releases the admission mutex. The timeout test restores
   Running without cancelling accepted work. No pool, encryption, request or
   token lock is retained across drain.
3. **Full async lifetime:** run/matrix/retry hold AsyncContext across provider
   awaits and terminal SQL; image.download retains its lease across awaited
   download and filesystem completion. RegisteredRequest compares generation
   before cleanup. Cancel/reused-ID and dropped-future tests preserve counting.
4. **Snapshot and topology:** the shared SQLite online backup creates a
   standalone destination. Ordinary root copying excludes the main SQLite
   file, sidecars and data-path.json. Source/target overlap is canonicalized;
   commands reject fixed-root overlap. The Windows junction test covers an
   existing alias without copying or source damage.
5. **Pointer and rollback:** per-entry promotion preserves the target's root
   pointer. Old target entries stay in a unique backup until target usability
   and atomic sibling-file pointer replacement succeed. Rollback restores moved
   entries and retains named recovery locations if rollback fails.
6. **Pending reads:** path selection keeps reads on the old source. The common
   read seam opens SQLite READ_ONLY connections in PendingRestart. Mutation
   connections and persistent-content operations return CONFLICT. Prompt copy,
   settings, history and evaluation reads are exercised. rules.scan and
   security.unlock have direct blocked-adapter regressions.
7. **Restore/recovery:** both use replace_active, drain before removing the old
   pool, preserve pointer bytes, and reopen validated replacement data read-only.
   Safe failures rebuild the old pool before Running resumes. Failed rollback
   or failed reopening sets FailedClosed and a structured init error.
8. **Startup and compatibility:** the platform-base resolution failure has no
   current-directory fallback. Pointer validation occurs before storage setup.
   No wire name, DTO field, schema, error-code value or sibling-root layout
   changed. Services remain independent of Tauri.

No detached persistent-content writer was found outside the inventoried seams.
Startup initialization runs before readiness. Runtime controls, diagnostic logs,
OS window/autostart effects and updater installation remain outside the approved
content-lease guarantee. Source inventory alone is not execution evidence.

## Fontdb five-file increment

The independently recalculated hashes match final-verification.json for all five
approved files: Cargo.toml, Cargo.lock, fontdb_compatibility.rs, Tuffy.ttf and
LICENSE.txt. Compared with the pre-increment snapshots, the manifest only changes
fontdb from 0.23 to 0.24. The lock delta replaces fontdb 0.23.0 with 0.24.0 and
removes ttf-parser 0.25.1, core_maths 0.1.1 and libm 0.2.16. All other locked
packages and lock metadata remain unchanged. Earlier rusty-s3 fixes are retained.

Tuffy.ttf is 172324 bytes with SHA256
b97cd5005278b24aabb69b8b6ead98860955599558f6e8119483b575a5fdce98.
The preserved 404-byte license has SHA256
b84fdd2c3da5db56385cdbb639795e90aa3e035c53bc3591135f18df3331451f.
Both hashes match the retained upstream fontdb 0.24.0 provenance receipt.

The three deterministic tests verify the Tuffy family, duplicate-load
enumeration/sort/dedup behavior, malformed bytes and a truncated SFNT header.
The existing system-font test passes but permits an empty result. The fixture
test supplies the nonempty enumeration assertion. Neither test establishes
native system-font discovery on every platform.

The supported receipts report 3 fixture tests and 1 existing system-font test
passed. The first targeted Clippy failure came from concurrent T05 code; the
retained second receipt passes. This maintenance change vendors a minimal
ttf-parser 0.25.1 subset inside fontdb. Removing the external package warning
does not prove that a suspected unpublished parser issue was repaired or is
unreachable. The child report and test comments preserve that distinction.

## Earlier settled repairs and delivery boundary

T01/T02/T03/T04/T06/T07 retain the review in strong-review.md and the subsequent
supported-gate settlement. The delivery isolation report independently verifies
35 Python tests against both the current local beta.4 runtime and committed
beta.3 with only the task adapter patch. The tested patch and applied patch have
the same normalized bytes and AST. Unrelated DSH/scaffold changes remain outside
the task commit. No current product conclusion relies on the initial gate alone.

review-final-source-20260930.json verifies the unchanged 128-handler registry,
complete inventory coverage and current source hashes. Only commands/data_path.rs
differs from the implementer's source handoff because of F3. Font hashes match
their final receipts. The coordinator owns final staging and the independent
20-file pre-existing-change preservation check.

## Findings (not fixed)

- No unresolved defect in the reviewed approved product scope.
- Seven dated Cargo audit warnings remain: six unmaintained and one unsound.
  The retained audit reports zero vulnerabilities, without suppressions. The
  remaining upstream/MSRV migrations are outside this bounded update. No
  blanket dependency-safety claim is made.
- T08-B fresh authenticated harness sessions, native model/permission/resume
  behavior, generated Kimi reference repair and global Codex/Trellis environment
  repairs remain outside this local acceptance. Existing reports record the
  unresolved environment state. No trust or permission defaults were changed.
- T08-C native two-launch restart, isolated WebView/import behavior, arbitrary
  external-process handles and other-platform behavior remain unverified.
  Crash/power-loss durability and external-process target locking are excluded
  from the approved transaction guarantee.
- Hosted CI, provider credentials, signing and updater release acceptance were
  not run. Local task archival must retain those evidence boundaries.

## Verification

- Reviewer focused test: PASS, 1/1, Rust 1.88 and locked dependencies.
- Reviewer formatting: PASS for the changed Rust test file.
- Source/inventory/hash checks: PASS after correcting the review script's
  shell-regex escaping. The final JSON records the exact comparison method.
- Implementer focused receipts: data_path 47, state 18, sync service 29,
  commands 31 and settings-store 23 passed. Groups overlap and must not be summed.
- Lint: PASS. Final supported Rust fmt/Clippy includes F3.
- TypeCheck: PASS. The final supported frontend build completes.
- Complete tests: PASS. The final gate reports 35 Python tests, 26 calendar
  tests in each of three zones, 512 frontend tests in 64 files, and 586 Rust
  tests with zero failures. One existing credential-dependent Rust smoke test
  remains ignored.

The final aggregate receipts are delivery-final-just-ci.json/log and
delivery-final-test-summary.json. The gate ran from 09:59:30 to 10:02:36 UTC
with isolated Node 22.23.3, npm 10.9.9 and Rust 1.88.0. All 39 frozen source and
check files are unchanged according to the final manifest check. The reviewer
read the final receipt, summary and log before closing this report. Local
checks do not close the native, hosted, provider or dependency-warning limits.

Reviewer evidence uses unique names in this parent execution directory.
No Git commit, task archive, model/provider request or native application launch
was performed by this reviewer. Main owns the authorized delivery sequence.
