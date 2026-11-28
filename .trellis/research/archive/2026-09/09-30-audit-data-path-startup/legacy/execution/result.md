# T05 implementation result

Date: 2026-09-30. Role: trellis-implement. Scope: approved PRD and recommended
scope amendment. The user approved the recommended behavior before source edits.
The parent owns final review, complete CI, shared specification, commit and archive.

## Result and source ownership

The configured data directory is selected before storage initialization. The
bootstrap pointer remains at platform-default data/data-path.json after each
selection. Media, rule, backup and log roots stay fixed.

AppState now owns atomic admission and complete-operation RAII leases. The
exclusive transition rejects new content operations and waits at most 30 seconds
for admitted work. Commands run the wait and filesystem work on a blocking worker.
Accepted evaluations are not automatically cancelled. Cancelling or reusing a
request ID cannot release an operation lease. Completion of an old request cannot
remove the replacement request from the cancellation registry.

Migrate and overwrite stage an online SQLite backup after drain. Ordinary copying
excludes the root pointer and SQLite main/sidecar files. Per-entry promotion keeps
the prior target until target validation and pointer publication succeed. The
pointer is serialized, flushed, parsed, and replaced from a unique sibling file.
Default-target promotion, recovery and backup restore preserve pointer bytes.
Returned failures roll back changed target entries. A failed rollback retains the
named target, backup and staging paths and closes content admission.

Successful path changes retain readable source data until restart and reject
content writes with CONFLICT. Recovery and backup restore share the exclusive
owner, close the drained pool, and reopen a read-only pool on the restored data.
In-place replacement keeps restartRequired true in data.getStatus. Failed pool
reopening leaves readiness false with a structured startup error.

The source handoff is complete. The independent checker owns any further source
fixes. Source hashes describe the implementer handoff, not later reviewer edits.

## Changed files

The implementer changed these 23 files:

- src-tauri/src/state.rs
- src-tauri/src/lib.rs
- src-tauri/src/services/data_path.rs
- src-tauri/src/services/sync.rs
- src-tauri/AGENTS.md
- src-tauri/code_map.md
- src/features/settings/settingsStore.test.ts
- src-tauri/src/commands/mod.rs
- src-tauri/src/commands/data_path.rs
- src-tauri/src/commands/startup.rs
- src-tauri/src/commands/window.rs
- src-tauri/src/commands/evaluation.rs
- src-tauri/src/commands/sync.rs
- src-tauri/src/commands/media.rs
- src-tauri/src/commands/dashboard.rs
- src-tauri/src/commands/prompt.rs
- src-tauri/src/commands/prompt_type.rs
- src-tauri/src/commands/folder.rs
- src-tauri/src/commands/version.rs
- src-tauri/src/commands/settings.rs
- src-tauri/src/commands/security.rs
- src-tauri/src/commands/rules.rs
- src-tauri/src/commands/portable.rs

The eight other command readers use read_conn. rules.scan, security.unlock,
settings updates and usage increments remain mutation operations. Media, export,
backup and cache writers use complete-operation leases. Evaluation pool clones
remain inside lease-owning async contexts. Existing services remain Tauri-free.
No wire name, DTO field, error-code value, SQLite schema, dependency, sibling
runtime root, SSRF rule, user data or credential changed in T05.

Backend instructions and the code map document admission and path ownership.
The parent writes the shared data-path specification and index. These application
contracts apply to Claude Code, Codex, Grok Build, Kimi Code and OMP. Harness and
model selection do not change the operation or verification boundary.

## Verification receipts

Every receipt is under the parent execution directory. Commands used the approved
isolated Node 22.23.3/npm 10.9.9/Rust 1.88.0 environment and synthetic temporary
files. All Cargo acceptance commands use the locked dependency graph.

| Receipt label | Command/filter | Result |
| --- | --- | --- |
| t05-data-path-02 | cargo test ... data_path:: --lib | 47 passed, 0 failed |
| t05-state-01 | cargo test ... state::tests --lib | 18 passed, 0 failed |
| t05-sync-01 | cargo test ... services::sync::tests --lib | 29 passed, 0 failed |
| t05-commands-03 | cargo test ... commands:: --lib | 31 passed, 0 failed |
| t05-settings-01 | npx vitest run src/features/settings/settingsStore.test.ts | 23 passed, 0 failed |
| t05-clippy-02 | just clippy; all targets, -D warnings | Exit 0 |
| t05-fmt-check-01 | just fmt-check | Exit 0 |
| whitespace.log | git diff --check over the 23 owned files | Exit 0, no whitespace diagnostics |

The groups overlap. Do not sum their test counts. The final commands group covers
startup, sync adapters, stateful data handoff and evaluation adapter tests. The
window adapter has no colocated commands::window tests. Parent complete CI will
exercise existing window service/integration tests and all remaining Rust tests.

Only explicitly owned Rust files were formatted, using rustfmt 1.88 with
skip_children=true. The fontdb owner changed Cargo.toml/Cargo.lock concurrently;
T05 did not edit those files or the new font fixture/test. t05-compile-02 includes
that dependency rebuild and exited 0. The final parent gate must pin the final
combined revision/hash set.

## Retained failures and corrections

- The original audit first-failure evidence remains in parent
  research/evidence/product-probe-run.log and product-audit.md. The startup
  resolver previously ignored the persisted selection.
- t05-compile-01 exited 101 because two pre-existing assertions still expected
  Option-free read_configured_path output. The updated assertions preserve the
  strict missing-versus-invalid contract; t05-data-path-01 then passed 33 tests.
- t05-commands-01 exited 101 because the new paused-matrix fixture omitted a
  required evaluator. The fixture now creates a deterministic exact evaluator.
  No product validation was weakened. t05-commands-02 passed 29 and the final
  t05-commands-03 passed 31 tests.
- The parallel fontdb Clippy run reported a T05 unused import and nonminimal
  admission boolean. Both were corrected in T05 without lint suppression.
- t05-clippy-01 exited 101 because a Windows-only permission test reset the
  readonly bit with set_readonly(false). The test now restores the captured
  original permission object. t05-clippy-02 passed with the original -D warnings.

## Named regression evidence

| Contract | Exact test names |
| --- | --- |
| Atomic admission, reader/writer drain | state::tests::handoff_drains_accepted_operations_and_blocks_later_requests |
| Bounded timeout preserves accepted work | state::tests::timeout_preserves_accepted_work_and_reopens_admission |
| Cancel/reused ID independence | state::tests::cancellation_and_reused_ids_do_not_release_operation_leases |
| Unwind, protected replacement | state::tests::operation_unwind_releases_count_and_protected_handoff_stays_closed |
| Pool-acquire failure releases lease | commands::tests::failed_pool_acquisition_releases_operation_lease |
| Actual WAL commit before snapshot | commands::data_path::tests::wal_handoff_waits_for_commit_and_rejects_later_writes |
| Async run/matrix/retry gap | commands::evaluation::tests::run_matrix_and_retry_leases_span_await_and_cancellation_finalization |
| Future drop | commands::evaluation::tests::dropped_async_context_releases_pool_owner_and_admission |
| Filesystem completion and rejected later outputs | commands::data_path::tests::filesystem_operation_drains_and_pending_mutations_create_no_output |
| Shared exclusive owner | commands::data_path::tests::recovery_restore_and_apply_share_exclusive_admission |
| Supported readonly queries and rejected SQL | commands::tests::pending_reads_cannot_write_and_hidden_writers_never_enter_services |
| Hidden writer adapters | commands::rules::tests::pending_scan_cannot_write_rule_status; commands::security::tests::pending_unlock_cannot_enter_legacy_rekey_path |
| Snapshot/promotion/publication rollback | services::data_path::tests::snapshot_promotion_and_pointer_failures_restore_exact_target_and_pointer |
| Pointer failure restores admission | commands::data_path::tests::pointer_failure_restores_writes_and_same_source |
| Failed rollback recovery evidence | services::data_path::tests::failed_rollback_retains_exact_recovery_locations; commands::data_path::tests::failed_replacement_rollback_closes_readiness_and_admission |
| Missing/foreign/corrupt/future target | services::data_path::tests::switch_rejects_missing_foreign_corrupt_and_future_database_without_initialization |
| Reviewed usability correction | services::data_path::tests::readonly_selected_database_is_rejected_before_pointer_publication |
| Repeated default-target promotion | services::data_path::tests::pointer_replacement_is_complete_and_copied_pointer_never_becomes_authority |
| Topology and Windows junction aliases | services::data_path::tests::topology_rejects_same_ancestor_descendant_and_alias_without_copying; services::data_path::tests::windows_junction_alias_cannot_replace_source |
| Recovery pointer and readonly/status | commands::data_path::tests::recovery_reopens_only_readonly_connections_and_preserves_default_pointer |
| Backup restore readonly/status and safe failure | commands::sync::tests::backup_restore_unloads_pool_and_restores; commands::sync::tests::backup_restore_unknown_id_reopens_pool |
| Pointer excluded from snapshots | services::data_path::tests::recovery_and_backup_copy_never_replace_bootstrap_pointer |
| Invalid/unavailable bootstrap config | commands::startup::tests::configured_selection_fails_before_default_database_creation; commands::startup::tests::unavailable_or_unreadable_selection_does_not_create_replacement_library |
| Repeated restart/root agreement | commands::startup::tests::restart_uses_last_selection_and_keeps_sibling_roots |

The async-gap test runs six cases: run, matrix and retry, each completing normally
and after cancellation. The provider uses a one-shot signal and a semaphore.
The assertion observes zero checked-out pool connections while the operation
lease still prevents a snapshot. WAL and operation tests use barriers/condition
variables. Timeout tests use an injected zero deadline, not sleep-only race proof.

The readonly target test exercised Windows file readonly permissions. The
junction test created and removed a synthetic local junction. These are local
filesystem results. They do not prove native Tauri restart or arbitrary external
process handle behavior.

command-admission-inventory.json contains all 128 registered command annotations
and the admission/helper anchors found in each body. This is source evidence,
not a substitute for the asynchronous or database tests. test-inventory.json lists
all exact Rust test names in the edited files. source-sha256.json captures the
handoff source hashes.

## Acceptance boundaries and remaining work

The implementation covers T05 AC1-AC8 at the source and synthetic service/command
boundary. The parent must finish independent review and the complete just ci gate
before final implementation acceptance. This worker did not run just build,
just test or just test-rust separately because the parent owns the final combined
just ci. Earlier parent receipts are not new T05 acceptance evidence.

T08-C actual isolated native two-launch acceptance remains unrun and requires its
own authorization. No production path switch, live provider, credentials, desktop
application launch, signed updater, hosted CI or fresh harness session ran here.
Crash/power-loss durability and external-process target locking remain outside the
approved guarantee. User authorization for local commit/archive is owned by the
parent; the implementer made no Git commit or lifecycle changes.

## Coordinator delivery addendum (2026-09-30)

The final combined supported gate passed: Python 35, timezone 26 in each of
three zones, frontend 512 in 64 files, Rust 586 passed and one existing ignored
provider test. Build, formatting, and all-target Clippy passed. The final reviewer
added the pool-reopen failure regression. See the parent execution/
implementation-report.md and delivery-final-just-ci.json/.log. Earlier tables
remain historical increment evidence. The user authorized local commits and
administrative archival; native/hosted acceptance remains unverified.
