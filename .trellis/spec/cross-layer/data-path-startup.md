# Data Directory Startup and Handoff

## 1. Scope / Trigger

Apply this contract to data-directory selection, startup, backup restore,
recovery, and commands that hold database or filesystem resources. It applies
to Claude Code, Codex, Grok Build, Kimi Code, and Oh My Pi (OMP). The Tauri-free operations in `crates/core/src/commands/` own admission and
runtime state. The data-path service owns validation,
snapshots, replacement, and pointer publication without Tauri.

Only the directory containing `prompthub.db` moves. Media, rule, backup, and
log roots remain under the platform application-data base. No wire fields,
schema changes, or error codes are added.

## 2. Signatures

- `bootstrap_config_path(base: &Path) -> PathBuf` returns
  `<base>/data/data-path.json`. The location does not follow selected data.
- `resolve_startup_paths(base: &Path) -> Result<RuntimePaths, AppError>` validates
  selection before database initialization.
- `state_from_base(base: &Path) -> AppState` records selection failure;
  `run_startup(&AppState)` preserves that failure and keeps readiness false.
- `DesktopClaim::into_existing_state()` requires an existing writable library.
  The claim owns the root before selection, and `run_startup` retains this
  policy through deferred initialization and pool creation.
- `AppState::admit(write: bool) -> Result<OperationLease, AppError>` admits
  one complete operation. Hold the lease through every await and final write.
- `AppState::begin_handoff(timeout: Duration) -> Result<HandoffLease, AppError>`
  drains operations. Commands use a 30-second limit in a blocking worker.
- `commands::data_path::replace_active` shares the exclusive gate for backup
  restore and recovery and reopens validated data for read-only access.
- Native Settings owns an in-process `commands::data_path::maintenance::Preview`.
  Confirmation consumes it even on failure. Bind it to the operation, library,
  authorization and canonical paths; revalidate after draining. A new attempt
  needs a new preview. Do not expose the handle on the wire.
- A local ZIP export has its own cancellation handle and operation lease.
  Keep admission through final publication or partial-file cleanup. Dropping
  a Settings pane must not release another export's lease.

Wire names remain `data.getPath`, `data.getStatus`, `data.previewChange`,
`data.applyChange`, `data.recoveryScan`, `data.recoveryPreview`, and
`data.recoveryApply`. Commands preserve `CommandResult<T>`.

## 3. Contracts

`data.applyChange` retains `targetPath`, `action`, and `confirmToken`. Actions
remain `migrate`, `switch`, and `overwrite`. The target is an absolute directory
containing the database. Confirmation is bound to operation kind and target
and consumed once. Preview does not copy or publish data.

`DataPathStatus` retains `activePath`, optional `configuredPath`, and
`restartRequired`. `ApplyResult` retains `restartRequired` and `configuredPath`.
`restartRequired` reflects `PendingRestart` even when in-place restore leaves
the configured path equal to the active path.

The pointer contains camelCase `dataPath` and `updatedAt`. Only a missing pointer
selects the default layout. Only an absent default database permits creation.
Validate an existing default file read-only before opening a pool, just as for
an explicit selection. An invalid or unreadable pointer must not initialize a
replacement default database. Preserve the structured startup error.

### Development launch modes

`just dev`, `just gpui-dev` and `just gdev` select a fresh, retained temporary
root even if the parent supplied one. Show the temporary session and
`just dev-live` in every locale. An empty unfiltered library explains isolation;
a filtered result with no matches offers reset, not first-use instructions.

`just dev-live` warns about writes and upgrades, rejects an inherited test data
root and uses the ordinary Tauri application identity and matching helper.
Acquire the shared owner before reading the stable pointer. Apply the same
identity, integrity and write checks at both default and redirected locations.
Do not create, switch or fall back to another library. Open version inspection
and backup sources read-only. Bind validation to the selected file's OS
identity and SQLite `user_version`, not just its name or table layout.
Verify the actual SQLite connection at inspection, inside the backup read
transaction and before each migration step. File identity and version alone
do not catch an in-place overwrite. For a live upgrade, compare the saved
standalone backup with an online snapshot of the migration transaction,
including committed WAL pages. Keep that transaction through the last upgrade
step; a mismatch, a missing backup or a failed write promotion aborts the
upgrade. Allow disk space for one additional temporary snapshot during this
check. A directory-only backup cannot authorize an upgrade. Every writable pool
connection, including reconnects and rollback reopens, must omit
`SQLITE_OPEN_CREATE`, reject read-only fallback and verify the same file
at the current version before applying write PRAGMAs. Ordinary installed
first run can still create an absent default database when no pointer exists.

An acknowledged live activation returns status 73 to the launcher, which
reports success and explains how to quit the owner, including its tray.
Failed activation is an error, never permission to try another writer.
Show the active location only in local data-directory settings. Keep paths,
database contents and unredacted screenshots out of shared evidence.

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
With `PROMPTHUB_TEST_APP_DATA_ROOT`, both processes use the same prepared
absolute root and isolated desktop instance identity. Without it the desktop
uses the platform application data directory and its ordinary single instance.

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
Both desktop adapters call `claim_desktop` before creating a window and defer
pointer resolution to the winner. A second launch signals a separate, same-user
activation endpoint for that root. Only the desktop consumes this signal.
Neither a helper request nor a failed connection may request focus. Stop both
listeners before dropping the owner's last database handle.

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
before inspection, independently of helper admission.
First-run initialization, migration, FTS setup
and evaluation recovery belong to desktop startup. Do not create a replacement
database on a failed offline open.

All three helper writes trim input tags, drop empty strings and keep the first
occurrence of each exact tag in input order. A single-prompt tag edit takes a
SQLite IMMEDIATE transaction before checking visibility, tags or version.
Private and missing IDs return the same `NOT_FOUND` error. Append preserves
existing tags and their order. Replace requires the just-confirmed
`expectedVersion`, including for a clear or a no-op. A stale version returns
`CONFLICT` and asks the caller to reread. A change in values or order updates
the tag list and appends one immutable revision in that transaction. An exact
match retains the current revision. The ID, version and actual tags in the
receipt come from the transaction and are returned after commit. Both the
console and the skill require a nonempty ID, a positive integer version and
an array of strings. Tag receipts must identify the requested prompt. A
malformed success receipt after dispatch is an unconfirmed write (exit 2).

Desktop editors omit unchanged tags from their update patch and take the
saved tag list from the response. An explicit desktop tag edit still replaces
the list. Only one save can be pending per editor. Tag edits made while it is
pending remain in the draft and the next save compares them to the receipt.
Desktop partial updates read omitted fields under the write lock so
a body or privacy save preserves tags committed by another writer.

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
   replacement after reopening a read-only pool.
7. Resume normal operation after an error only when rollback is complete. Failed
   rollback or failed post-publication reopening keeps readiness and writes
   closed. Preserve recovery locations and original failure evidence.

## 4. Validation & Error Matrix

| Condition | Error / required state |
| --- | --- |
| Invalid JSON, relative target, missing/foreign/corrupt/future database | `VALIDATION`; no default database creation or pointer publication |
| Pointer read failure, selected database write-access failure, or directory probe failure | Existing `IO` error; readiness false on startup; old pointer retained before publication |
| Selected database read, identity, version, or integrity validation fails | `VALIDATION`; no replacement database creation or pointer publication |
| Live selection replaced or version changed after validation | `DatabaseAccess` at inspection or pool open, `Backup` at snapshot; no ready state, migration of the substitute or backup of the wrong file |
| Unknown action, overlapping topology, invalid/used confirmation | `VALIDATION`; no target replacement |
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
  Exercise reconnect after withdrawal or replacement, ordinary first run,
  both activation orders and online/offline helper routing. Use the
  [cross-shell replay](../../../migration/native/README.md#cross-shell-helper-replay-22-migration-checkout-only)
  for isolated process tests, not as proof of a real launcher or window.
- In a disposable Windows account only, unset both test overrides, seed
  synthetic default and redirected libraries through Tauri, and exercise the
  actual recipes twice per selection. Compare IDs, revisions, folders, tags,
  settings, media and locked privacy state. Edit in GPUI, quit fully and check
  the same revision in Tauri. Repeat contention and error cases separately.
- Frontend: existing settings-store restart and error behavior stays compatible.
- Run `just ci` and `just legacy-ci` for shared startup changes. Fixture
  tests do not establish native restart, crash/power-loss durability,
  or fresh authenticated harness acceptance. Check OS ownership with two
  independent processes, including a contender after abnormal owner exit.

## 7. Failure Pattern and Required Pattern

Failure pattern: release admission before awaiting a provider, then reacquire
an unguarded connection for final persistence. Handoff can copy an incomplete
operation between those steps.

Required pattern: acquire one `OperationLease` before the operation, retain the
lease across awaits, obtain database handles through the admitted command seam,
and drop handles before the lease. Handoff runs in a blocking worker and starts
copying only after every accepted lease drains.
