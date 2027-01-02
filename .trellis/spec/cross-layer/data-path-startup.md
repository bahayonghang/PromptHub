# Data Directory Startup and Handoff

## 1. Scope / Trigger

Apply this contract to data-directory selection, startup, backup restore,
recovery, and operations that hold database or filesystem resources.
`native/src/startup.rs` coordinates the desktop claim and endpoint.
`crates/core/src/commands/` owns readiness and admission through `AppState`.
The data-path service owns selection, validation, replacement and pointer
publication; storage supplies consistent SQLite snapshots.

Only the directory containing `prompthub.db` moves. Media, rule, backup, and
log roots remain under the platform application-data base.

## 2. Signatures

- `bootstrap_config_path(base: &Path) -> PathBuf` returns
  `<base>/data/data-path.json`. The location does not follow selected data.
- `resolve_startup_paths(base: &Path) -> Result<RuntimePaths, AppError>` validates
  selection before database initialization.
- `claim_desktop(base: PathBuf) -> Result<Option<DesktopClaim>, AppError>`
  acquires ownership before opening a window. `Some` owns the root; `None`
  means another desktop acknowledged activation. Only the owner resolves
  the pointer, on the startup worker.
- `DesktopClaim::into_state()` selects ordinary startup.
  `into_existing_state()` uses `resolve_existing_startup_paths` to retain an
  `ExistingDatabase` through deferred initialization and pool creation.
  `state_from_base` acquires an explicit root without activating another owner.
- Preserve selection errors on `AppState`. After successful selection, bind
  `DesktopEndpoint` before `run_startup(&AppState)`. Set readiness only after
  directory checks, storage initialization, FTS setup, interrupted evaluation
  finalization and pool installation. Failures leave readiness closed.
- `AppState::admit(write: bool) -> Result<OperationLease, AppError>` admits
  one complete operation. Hold the lease through every await and final write.
- `AppState::begin_handoff(timeout: Duration) -> Result<HandoffLease, AppError>`
  drains operations. Commands use a 30-second limit in a blocking worker.
- Settings uses `commands::data_path::maintenance::Preview::{path,backup,recovery}`
  and `Preview::confirm(&self, state: &AppState, recovery_available: bool)`.
  A preview is an in-process handle, not a path supplied again on confirmation.
  Data & Backups may present only one actionable maintenance confirmation.
  A competing or obsolete result cannot replace its target, release its
  input guard or reopen the decision after cancellation. Leaving the page
  or losing authorization invalidates pending previews, not submitted work.
- A local ZIP export has its own cancellation handle and operation lease.
  Keep admission through final publication or partial-file cleanup. Dropping
  a Settings pane must not release another export's lease.

## 3. Contracts

`Preview::path` requires an absolute directory. Resolve aliases before
classifying it: the active directory is `Current` (not confirmable); explicit
`Overwrite` replaces a validated target; otherwise a missing or empty target
means `Migrate`, and an existing nonempty target must validate for `Switch`.
Switch adopts the target without copying. Preview never copies or publishes.
Bind the operation, active selection, canonical target and authorization
generation. Consume confirmation once, even on error. Revalidate after
draining for path changes, `Restore` and `Recover`. Check recovery availability
at preview and confirmation. `Delete` validates a backup under a write lease;
it does not replace the active library or require restart.

`data_path_get_status(&AppState)` returns `DataPathStatus` with `active_path`,
optional `configured_path` and `restart_required`. Check `PendingRestart`
even when an in-place restore leaves both paths equal.

The stable pointer stores an absolute `dataPath` and an ISO-8601 `updatedAt`.
Only a missing pointer selects the default layout. An unreadable pointer,
including a dangling link, is not missing. Only ordinary desktop startup
with no pointer and no default database may initialize a new library.
Validate any existing file read-only: require a regular file, supported
`user_version`, the required prompt and revision columns, and exactly `ok`
from `PRAGMA integrity_check`. Preserve the structured startup error; never
create a replacement default on selection failure.

### Development launch

`just dev` launches the release `prompthub-native --existing-library` against
`dirs::data_dir()/com.prompthub.desktop`, the same base used by the installed
desktop and helper. Warn that this can write data and upgrade the schema
after a safety backup. Reject an inherited `PROMPTHUB_TEST_APP_DATA_ROOT`
before claiming the root and remove `PROMPTHUB_TEST_INSTALL_ROOT` from the
child environment. Do not use this recipe for ordinary automated checks.

The existing-library policy requires a writable database at either the
default or redirected location. Acquiring the root may create the base
directory; it must never initialize a missing database, change the pointer
or try a different library. Open version inspection and backup sources
read-only. Bind validation to the selected file's OS
identity and SQLite `user_version`, not just its name or table layout.
Verify the actual SQLite connection at inspection, inside the backup read
transaction and before each migration step. File identity and version alone
do not catch an in-place overwrite. For an existing-library upgrade, compare the saved
standalone backup with an online snapshot of the migration transaction,
including committed WAL pages. Keep that transaction through the last upgrade
step; a mismatch, a missing backup or a failed write promotion aborts the
upgrade. Allow disk space for one additional temporary snapshot during this
check. A directory-only backup cannot authorize an upgrade. Every writable pool
connection, including reconnects and rollback reopens, must omit
`SQLITE_OPEN_CREATE`, reject read-only fallback and verify the same file
at the current version before applying write PRAGMAs. Ordinary installed
first run can still create an absent default database when no pointer exists.

An acknowledged `--existing-library` activation returns status 73 to the
launcher, which reports success and explains how to quit the owner, including
its tray. The second process does not open the library.
Failed activation is an error, never permission to try another writer.
Keep full paths in local Settings (Data & Backups and General & System),
not startup diagnostics or shared evidence. Exclude database contents and unredacted
screenshots from shared evidence.

### Local desktop helper

[Spec #12](https://github.com/bahayonghang/PromptHub/issues/12) owns the agreed
six-action v1 protocol. Its first delivery, [#13](https://github.com/bahayonghang/PromptHub/issues/13),
owns offline `status` and `create`. [#14](https://github.com/bahayonghang/PromptHub/issues/14)
adds online routing through the same domain dispatcher. [#15](https://github.com/bahayonghang/PromptHub/issues/15)
adds non-private search and readback in both modes. Offline reads reuse the
validated read-only WAL-aware connection. See [prompt library foundations](prompt-library-foundations.md).
[#16](https://github.com/bahayonghang/PromptHub/issues/16)
adds `tags.add` and `tags.set` in both modes. [#17](https://github.com/bahayonghang/PromptHub/issues/17)
requires one real agent host, Codex, in both desktop modes. Native desktop,
tray and focus evidence is also required. Other agent hosts are outside the
acceptance scope.

The desktop and helper take the same per-user OS lock before resolving the
startup pointer and release it after their last database handle closes. The
lock identity follows the canonical application data root across data moves.
The lock and local endpoint live outside the data, backup and migration trees.
For ordinary process tests, give both processes the same
`PROMPTHUB_TEST_APP_DATA_ROOT`. It must be an existing absolute directory;
canonicalize it before computing the root identity. Without it both use
the platform application-data base. `--existing-library` rejects this override.

Helper processes first take a separate per-user, per-root OS lock. An offline
helper holds it until its database handles and root ownership close. Contenders
wait up to two seconds and return a pre-dispatch `CONFLICT` if still blocked.
When the desktop owns the root, the helper releases this admission lock and
connects once to the desktop endpoint.
Windows uses a local-only named pipe with a protected current-user SID DACL and
checks its owner before sending data. Unix uses a domain socket in the verified
0700 runtime directory and checks the peer UID at both ends. The desktop binds
after acquiring the root and before storage initialization. Its listener uses
the same readiness gate, `conn` for mutations and `read_conn` for reads.
A second desktop launch signals a separate, same-user
activation endpoint for that root. Only the desktop consumes this signal.
Neither a helper request nor a failed connection may request focus. Stop both
listeners before dropping the owner's last database handle.

The console validates one UTF-8 JSON object before root access. Require
`protocolVersion: 1`, an `action` and an `input` object. Reject unknown
fields. The eight actions are `status` (empty input), `create` (nonblank
`title` and `userPrompt`, optional `systemPrompt`, `tags`, `agents` and
`models`), `search` (optional `keyword`, `tags`, `agents`, `models`,
`unassignedAgents`, `unassignedModels`, `limit`, `offset`, rejecting
per-dimension `unassigned*` + non-empty values with `VALIDATION`), `get`
(`id`), `tags.add` (`id`, `tags`), `tags.set` (`id`, `tags`,
`expectedVersion`), `classification.add` (`id`, optional `agents` and/or
`models`, rejecting `null` or omitting both) and `classification.set` (`id`,
optional `agents` and/or `models`, `expectedVersion`, preserving omitted
dimensions, clearing on `[]`, and rejecting `null` or omitting both). Return
`{ok:true,data}` or `{ok:false,error}`. `status` includes `protocolVersion`,
`helperVersion` and `mode` (`online` or `offline`).

Before any request bytes, desktop and helper exchange their protocol and
package versions. The desktop acknowledges an exact match. The private IPC
greeting distinguishes older peers that cannot verify releases. Each
length-prefixed UTF-8 JSON frame is limited to 16 MiB. Only the v1 action enum
is accepted. A version mismatch returns `CAPABILITY_UNAVAILABLE/versionMismatch`.
An unavailable owner before sending returns `CAPABILITY_UNAVAILABLE/desktopUnavailable`.
A missing or invalid acknowledgement after sending a write returns
`IO/outcomeUnknown` and exit 2. Check by searching and reading the library.
The helper never retries a dispatched request or switches routes on failure.

Offline opening requires an existing writable PromptHub database, a valid
identity and integrity check, the current schema version, and working prompt,
version, reference and FTS tables. Apply these checks to both default and
custom paths before mutation. The non-creating reader checks for SQLite writers
on the database and WAL shared-memory file before inspecting a snapshot.
A busy read returns `CONFLICT`. A write may wait up to the storage busy timeout
before inspection, independently of helper admission. Refuse a journal that
may require rollback. Verify FTS row coverage for public prompts, sync
triggers and compilable mutation statements. Open writers read-write without
creation and reject a read-only connection.
First-run initialization, migration, FTS setup
and evaluation recovery belong to desktop startup. Do not create a replacement
database on a failed offline open.

All five helper writes normalize tags (`trim`, drop empty, exact first-seen
order) and Target Agents/Target Models (`trim`, drop empty, case-insensitive
deduplication with canonical preset casing). Single-prompt tag and
classification edits take a SQLite IMMEDIATE transaction before checking
visibility, stored metadata or version.
Private, trashed and missing IDs return the same `NOT_FOUND` error. Append
preserves existing values and their order. Replace requires the just-confirmed
`expectedVersion`, including for a clear or a no-op; `classification.set`
preserves an omitted dimension untouched and clears a dimension only on an
explicit `[]`. A stale version returns `CONFLICT` and asks the caller to
reread. A change in values or order updates the record and appends one
immutable revision in that transaction. An exact match retains the current
revision. The ID, version and actual lists in the receipt (`id`,
`currentVersion`, `tags`, `agents`, `models`) come from the transaction and
are returned after commit. Both the console and the skill require a nonempty
ID, a positive integer version and arrays of strings. Mutation receipts must
identify the requested prompt. A malformed success receipt after dispatch is
an unconfirmed write (exit 2).

The editor omits unchanged tags from its update patch and takes the
saved tag list from the response. Explicit replacements use `EditorGuard`;
surface a `CONFLICT` with `details.field == "tags"` instead of overwriting
a concurrent edit. Only one save can be pending per editor. Tag edits made while it is
pending remain in the draft and the next save compares them to the receipt.
Desktop partial updates read omitted fields under the write lock so
a body or privacy save preserves tags committed by another writer.

### Handoff and admission

Admission states are `Running`, `Quiescing`, `PendingRestart`, and `FailedClosed`.

1. Enter `Quiescing` atomically before draining. Reject new content operations.
   Let accepted operations finish without cancelling them. Timeout restores
   admission before copying or publication. Do not hold admission, pool,
   encryption, or request-registry mutexes while waiting.
2. Count the complete operation, including async evaluation run/matrix/retry,
   media download, final persistence, and cancellation cleanup. Cancelled or
   reused request IDs must not release another operation's lease. Drop database
   and file handles before the lease. Background and hidden writers use the same
   admission boundary.
3. After drain, take a consistent SQLite online snapshot. Do not copy a live
   database or its WAL/SHM files as ordinary files. Validate database identity,
   supported schema version, integrity, and target usability before publication.
4. Reject canonical source/target overlap and overlap with fixed runtime roots.
   Preserve bootstrap `data-path.json` during per-entry promotion, including
   migration back to the default directory and restore/recovery there.
5. Keep previous target contents for rollback until pointer publication succeeds.
   Write, flush, validate, and replace the pointer from a unique sibling file.
   A copied pointer never becomes startup authority.
6. Successful publication enters `PendingRestart`. Queries use read-only SQLite
   connections; content writers return `CONFLICT`. Path selection keeps reads
   on the old source until restart. In-place restore/recovery reads the validated
   replacement after reopening a read-only pool and locking encryption to
   retire the previous key and invalidate pending UI reads.
7. Resume normal operation after an error only when rollback is complete. Failed
   rollback or failed post-publication reopening keeps readiness and writes
   closed. Preserve recovery locations and original failure evidence.

## 4. Validation & Error Matrix

| Condition | Error / required state |
| --- | --- |
| Invalid JSON, relative target, missing/foreign/corrupt/future database | `VALIDATION`; no default database creation or pointer publication |
| Pointer read failure, selected database write-access failure, or directory probe failure | Existing `IO` error; readiness false on startup; old pointer retained before publication |
| Selected database read, identity, version, or integrity validation fails | `VALIDATION`; no replacement database creation or pointer publication |
| Existing-library selection replaced or version changed after validation | `DatabaseAccess` at inspection or pool open, `Backup` at snapshot; no ready state, migration of the substitute or backup of the wrong file |
| Cannot bind the desktop endpoint | `IO` (`Endpoint`); no storage initialization |
| Changed pointer, overlapping topology, invalid/used confirmation | `VALIDATION`; no target replacement |
| Authorization changed, or recovery no longer available | `UNAUTHORIZED` or `CAPABILITY_UNAVAILABLE`, respectively; no replacement |
| Desktop owns the root but activation fails, or an offline helper owns it | `CONFLICT` (`Owned`); no second writer |
| New content write during quiescing or pending restart | `CONFLICT`; no database or filesystem output |
| Drain deadline expires or second handoff arrives | `CONFLICT`; accepted work preserved |
| Snapshot/promotion/publication fails and rollback succeeds | Original error; old pointer and target restored, admission resumes |
| Rollback or post-publication reopen fails | Structured error; `FailedClosed`, readiness false, no resumed writes |

## 5. Good / Base / Bad Cases

- Base: no pointer, default startup, and ordinary admitted reads/writes.
- Good: a WAL writer finishes before snapshot; its final commit appears in the
  migrated target. A later writer is rejected. Repeated restart and return to
  the default directory continue to use the same bootstrap pointer.
- Good: in-place recovery preserves the pointer and reports restart required
  while supported reads see the replacement.
- Bad: treating cancellation as proof of operation completion, checking only
  `ready`, copying live database files, replacing the default directory as a
  whole, or reopening writes after publication.

## 6. Tests Required

- State: barrier-controlled drain, timeout without cancellation, reused request
  IDs, unwind release, and fail-closed protected handoff.
- Commands: WAL commit before migration, filesystem lease drain, pending
  read-only queries, no output from blocked writers, restore/recovery
  exclusivity, failed rollback/reopen, and pending status after in-place restore.
- Evaluation: paused provider at async gaps for run, matrix, and retry; success
  and cancellation hold admission through final persistence.
- Services: invalid selection without initialization; canonical aliases and
  fixed-root overlap; repeated return-to-default; read-only target rejection;
  snapshot, promotion, and pointer faults; exact target/pointer restoration and
  retained recovery paths after rollback failure.
- Launch: withdraw validated default and redirected fixtures before version
  inspection, safety backup and pool creation. Require a visible failure,
  closed readiness, unchanged pointer (including absence) and no replacement.
  Repeat with older and same-version file swaps, including a v7 swap after
  backup, an in-place v7 overwrite and a WAL-only change. Verify no backup
  of a substitute and no writes to it. An unchanged v7 selection, including
  uncheckpointed commits, must produce a readable v7 backup before upgrading
  to v8.
  Exercise reconnect after withdrawal or replacement and ordinary first run.
- Use `native/tests/startup.rs`, `crates/core/tests/maintenance.rs` and the
  `crates/helper/tests/` ownership, online and offline cases with synthetic
  roots. Check contention between independent processes, a contender after
  abnormal owner exit, strict release matching, lost receipts and no helper
  focus. A process fixture does not prove window behavior.
- For a real `just dev` check, use only a disposable user account with both
  test overrides unset. Seed synthetic default and redirected libraries,
  open each twice, and compare IDs, revisions, folders, tags, settings,
  media and locked privacy state across full exits. Verify activation
  while visible and in the tray separately from reopening after Quit.
- Run `just ci` for shared startup changes. Fixture tests do not establish
  native restart, crash/power-loss durability, installation or authenticated
  agent-host acceptance.

## 7. Failure Pattern and Required Pattern

Failure pattern: release admission before awaiting a provider, then reacquire
an unguarded connection for final persistence. Handoff can copy an incomplete
operation between those steps.

Required pattern: acquire one `OperationLease` before the operation, retain the
lease across awaits, obtain database handles through the admitted command seam,
and drop handles before the lease. Handoff runs in a blocking worker and starts
copying only after every accepted lease drains.
