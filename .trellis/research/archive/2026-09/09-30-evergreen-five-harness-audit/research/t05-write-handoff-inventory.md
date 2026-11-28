# Research: T05 write inventory and migration handoff

- Query: Inventory commands and background paths that retain SQLite connections or commit mutations; design the exclusive data-directory handoff; identify scope changes requiring revised approval.
- Scope: Internal source and contract review; synthetic test design only.
- Date: 2026-09-30
- Parent task: `.trellis/research/archive/2026-09/09-30-evergreen-five-harness-audit`
- Child task: `.trellis/research/archive/2026-09/09-30-audit-data-path-startup`
- Status: **Design gate is not cleared. Obtain revised scope approval before T05 starts.**

## Findings

### Decision

Do not enable configured-path adoption with a resolver-only patch. Add one admission and drain owner to `AppState`. Attach an owned operation lease to every database or persistent-content operation. Use the same exclusive owner for migration, recovery, and backup restore. After validated target publication, reject user-content writes until restart. Preserve existing command names, payloads, error codes, sibling roots, and service independence from Tauri.

Three extra command files are mandatory to cover bypasses: `commands/evaluation.rs`, `commands/sync.rs`, and `commands/media.rs`. The proposed usable read-only interval also requires read classification in nine additional command files. The exact **12-file product scope expansion** is below. T05 remains unstarted by this researcher.

### Current ownership and demonstrated gaps

| Source evidence | Finding |
| --- | --- |
| `src-tauri/src/state.rs:75-92`, `:114-132` | `ready` is an atomic flag. The pool is cloneable. Taking the pool does not revoke outstanding pooled connections or cloned pools. No operation count or exclusive transition owner exists. |
| `src-tauri/src/commands/mod.rs:91-100` | `conn` checks ready, clones the pool, then returns a raw pooled connection. Admission and transition are not atomic; connection lifetime is not tracked. |
| `src-tauri/src/commands/evaluation.rs:37-70`, `:133-138`, `:140-201` | Run, matrix, and retry retain raw pool clones across awaits and obtain later connections outside the common command seam. |
| `src-tauri/src/services/evaluation.rs:1005-1057`, `:1070-1115` | A run reads inputs, awaits endpoint preparation, inserts a running row, awaits its provider, then writes terminal state through a new checkout. Zero current checkouts does not prove drain. |
| `src-tauri/src/services/evaluation.rs:1325-1368`, `:1390-1405`, `:1448-1462`, `:1502-1535` | A matrix commits initial rows and subsequent cell/progress/terminal updates. Cancellation can still write terminal state. |
| `src-tauri/src/state.rs:177-205` | Cancel removes a registry entry before completion; reused IDs replace tokens. Registry emptiness is not a completion signal. |
| `src-tauri/src/commands/data_path.rs:21-23`, `:63-81` | Pointer authority follows the selected data directory; apply has no drain. |
| `src-tauri/src/services/data_path.rs:548-576`, `:694-776` | Apply recursively copies live SQLite artifacts, promotes the target, deletes its previous-target backup, then writes the pointer. Pointer failure cannot restore the old target. |
| `src-tauri/src/services/data_path.rs:185-211` | Invalid/unreadable config is treated as absent; publication truncates the JSON directly. Both violate the approved startup/failure contract. |
| `src-tauri/src/commands/sync.rs:99-116` | Restore clears readiness and takes the pool without draining retained handles. |
| `src-tauri/src/commands/data_path.rs:105-120`, `services/data_path.rs:665-680` | Recovery replaces the active directory without draining or unloading its live pool. |
| `src-tauri/src/commands/media.rs:74-90`, `services/media.rs:570-584` | Image download retains a destination path across awaits and writes afterward. |
| `src-tauri/src/commands/window.rs:171-172`, `:431-433` | Cache deletion mutates `<active data>/cache` without any DB connection. |
| `src-tauri/src/storage/snapshot.rs:35-64`, `storage/mod.rs:33-36` | A shared online SQLite backup helper already exists. Reuse it. Snapshot consistency alone does not prove that accepted app writes finished. |

### Complete registered command inventory

`lib.rs` registers **128 handlers**: 127 handlers in 15 command modules plus `app_status`. The table covers all 128. **R** means content read; **W** includes SQL, filesystem content mutations, and output file creation; **A** means an asynchronous writer; **X** means exclusive directory replacement; **C** means runtime control. Filesystem output is W even when its SQL is read-only.

| Adapter / count | R commands | Other commands and lifetime |
| --- | --- | --- |
| `commands/dashboard.rs` / 1 | `dashboard.stats` | Synchronous `conn` borrow (`:8-10`). |
| `commands/prompt.rs` / 17 | `prompt.list`, `prompt.get`, `prompt.search`, `prompt.counts`, `prompt.copy`, `reference.list`, `tag.list` | W: `prompt.create`, `prompt.update`, `prompt.delete`, `prompt.duplicate`, `prompt.batchMove`, `prompt.batchTag`, `prompt.batchDelete`, `prompt.incrementUsage`, `tag.rename`, `tag.delete`. Each holds `conn` across its synchronous service (`:10-141`). |
| `commands/prompt_type.rs` / 2 | `promptType.list` | W: `promptType.create`; synchronous `conn` (`:8-20`). |
| `commands/folder.rs` / 5 | `folder.list` | W: `folder.create`, `folder.update`, `folder.delete`, `folder.reorder`; synchronous `conn` (`:8-40`). |
| `commands/version.rs` / 3 | `version.list` | W: `version.create`, `version.rollback`; synchronous `conn` (`:8-59`). |
| `commands/portable.rs` / 3 | `prompt.bundlePreview` | W: `prompt.bundleExport` writes a bundle and can target the active data root; `prompt.bundleImport` creates a safety backup, installs media, and commits SQL. Outer connection spans the complete synchronous operation (`:11-51`). |
| `commands/evaluation.rs` / 22 | `evaluation.profileList`, `evaluation.render`, `evaluation.runList`, `evaluation.runGet`, `evaluation.testSetList`, `evaluation.testSetExport`, `evaluation.evaluatorList`, `evaluation.matrixList`, `evaluation.matrixGet`, `evaluation.labelList`, `evaluation.labelHistory` | W: `evaluation.profileSave`, `evaluation.testSetSave`, `evaluation.testSetImport`, `evaluation.evaluatorCreate`, `evaluation.manualResult`, `evaluation.labelMove`, `evaluation.labelRollback`. A: `evaluation.run`, `evaluation.matrixRun`, `evaluation.matrixRetry` retain pool clones. C: `evaluation.cancel` must remain callable during drain; cancellation can cause later SQL (`:9-268`). |
| `commands/settings.rs` / 3 | `settings.get`, `settings.list_system_fonts` | W: `settings.update` writes SQL then runtime close/tray state. Font listing retains no DB connection (`:10-45`). |
| `commands/security.rs` / 5 | `security.status` | W: `security.setMasterPassword`, `security.changeMasterPassword`, **`security.unlock`** because v1 unlock migrates/re-keys SQL. C: `security.lock` changes key memory only (`:28-64`). |
| `commands/rules.rs` / 7 | `rules.list`, `rules.read` | W: **`rules.scan`**, `rules.save`, `rules.addProject`, `rules.removeProject`, `rules.deleteVersion`. Scan persists sync status. Rule files and snapshot side effects stay within the synchronous `conn` lifetime (`:16-70`). |
| `commands/data_path.rs` / 7 | `data.getPath`, `data.getStatus`, `data.recoveryScan` | C: `data.previewChange`, `data.recoveryPreview` issue memory tokens. X: `data.applyChange`, `data.recoveryApply`; neither owns a current DB lease (`:38-120`). |
| `commands/sync.rs` / 8 | `backup.list`; `webdav.test`/`s3.test` read settings briefly then await network without a retained connection | W: `data.exportZip`, `backup.create`, `backup.delete`. X: `backup.restore`. C: `data.exportCancel`. Backup opens a source connection inside the service; exports retain file handles (`:16-121`). |
| `commands/media.rs` / 20 | `image.list/read/exists/getSize`, `video.list/read/exists/getSize` | W: `image.save/saveBuffer/saveBase64/delete/clear`, `video.save/saveBuffer/saveBase64/delete/clear`. A: `image.download`. C: `media.select` changes a memory set. No SQLite lease covers these filesystem writers (`:18-195`). |
| `commands/window.rs` / 19 | `app.getCacheSize`, `app.getRuntimePaths` | W: `window.setCloseAction` through SQL; `app.clearCache` through filesystem. C: `window.minimize/maximize/restore/close/quit/hide/toggleVisibility/enterFullscreen/exitFullscreen/toggleFullscreen`. OS/runtime: `app.setAutoLaunch`, `shortcut.register`, `app.showNotification`, `app.openPath`, `app.revealPath`; no retained DB handle (`:175-465`). |
| `commands/updater.rs` / 5 | `app.getVersion`, `app.getPlatform`; `updater.check` is network work | `updater.download` stores bytes in memory. `updater.install` invokes the updater plugin (`:31-99`, `services/updater.rs:457-464`). No PromptHub DB connection. Install and process exit remain a separate lifecycle boundary. |
| `commands/mod.rs` / 1 | `app_status` | C: readiness/init-error report bypasses the ready gate (`:102-115`). |

Hidden-writer and nested-operation evidence:

- `prompt.copy` is read-only (`services/prompt.rs:1238-1288`). `prompt.incrementUsage` separately commits counter plus usage event (`:1300-1319`). Each backend invocation needs its own lease; a copy accepted earlier does not authorize a later increment after handoff.
- `rules.scan` issues `UPDATE rules` (`services/rules.rs:330-351`).
- `security.unlock` calls `persist_new_dek` for v1 credentials (`services/security.rs:226-279`).
- Bundle export destination can be any runtime root (`services/portable.rs:178-193`); write/rename occur at `:237-265`.
- Bundle import opens a safety-backup connection while the outer command already holds one (`services/portable.rs:895-958`), then commits at `:1045-1046`. The outer operation lease covers all nested work; the backup helper must not recursively acquire the exclusive handoff lease.
- Rule file writes, SQL commit, and snapshot removal all occur before synchronous service return (`services/rules.rs:397-438`, `:532-580`, `:609-632`).

### Background and non-command ownership

| Path | Required treatment |
| --- | --- |
| `commands/startup.rs:52-83`, `:94-116` | Startup schema inspection, safety backup, pool creation, schema/FTS migration, and interrupted-run finalization occur before ready. Validate configured selection before any of those writes. Startup owns pre-ready initialization. |
| `storage/mod.rs:444-500` | Pool creation applies WAL/timeout/foreign-key PRAGMAs. Track every application checkout and cloned-pool owner; current checkout count misses async workflows between checkouts. |
| `services/sync.rs:882-899` | Direct source connection belongs to backup service. Command backup needs an outer lease; startup and portable import already have distinct outer ownership. |
| `storage/snapshot.rs:41-64` | Destination connection belongs to the snapshot helper and closes before sidecar cleanup. Migration's exclusive owner encloses the helper. |
| `services/evaluation.rs:994-1115`, `:1283-1566` | Three registered async evaluation workflows retain write capability across awaits. Count the complete workflow, including cancellation finalization, not just each checkout. |
| `commands/media.rs:74-90` | Count the complete image-download future through final filesystem write. |
| `lib.rs:88-151`, `commands/window.rs:148-158`, `:374-378` | Setup, window/tray callbacks, and shortcut callbacks were inspected. Callbacks control windows or emit events; later frontend requests still enter backend commands. |
| Frontend timer search | `promptStore.ts:424` and `CommandPalette.tsx:37` delay searches; modal/copy/toast timers update UI. `autoSave` is a setting, but no autonomous save/backup loop was found. A later frontend writer still needs backend admission. |
| `services/ai.rs` | Async provider code exists, but current command modules/registry have no `commands/ai.rs` or registered `ai.request`. Do not count obsolete spec examples as active DB writers. |
| Logging/native plugins | Logging writes the unchanged log root. Network tests, updater work, native OS integration, and plugin internals do not use the inspected SQLite business-write paths. The content gate does not control external processes or abrupt exit. |

No autonomous Rust timer, spawned queue worker, or periodic user-content writer was found in the inspected production source. Searches covered `spawn`, `interval`, `thread`, async closures, pool references, direct connection opens, and registered callbacks. Production code was not truncated at the first test-only import/helper. This does not assert that r2d2/Tauri/plugins have no internal worker threads.

### Concrete handoff design

#### One admission owner

1. Keep startup readiness separate from `Running`, `Quiescing`, and `PendingRestart` data-access state. Put one gate, active-operation count, and exclusive owner in `AppState`. Use existing `CONFLICT` for rejected new operations. A rollback failure must leave admission closed with recoverable evidence.
2. Reserve an owned RAII lease atomically with the state check. An operation admitted before `Quiescing` increments the count; a later W request fails before pool acquisition or any service side effect. Do not use separate check/count updates.
3. Keep `conn` as the conservative W entry point but return a wrapper holding connection plus lease. Add `read_conn` for explicitly listed R routes. Services still receive `&rusqlite::Connection`. Drop the pooled handle before the lease signals completion. Do not let a raw pool clone escape the lease owner.
4. Replace evaluation's raw `async_context -> DbPool` with a `Send` owned context holding pool plus W lease. Retain that context through all awaits, final persistence, and request cleanup. Service/provider signatures can remain unchanged. Never hold a synchronous mutex guard across `.await`.
5. Add operation leases to filesystem-only media/sync/cache adapters. Use the same exclusive owner for path apply, recovery, and backup restore. Nested import backup stays within the import's outer lease.
6. After reserving admission, release the gate mutex before acquiring pool/encryption/service locks. Do not hold confirmation-token, pool, request-registry, or encryption mutexes while draining. Preserve connection -> encryption mutex -> transaction order from `.trellis/spec/cross-layer/prompt-evaluation-loop.md:63-73`.

#### Sequence and rollback

1. Validate action/token/path identity and canonical source-target topology without mutations. Consume the confirmation token in a short lock scope. Reject recursive source/target overlap and staging inside the source tree.
2. Atomically enter `Quiescing`. Reject new W operations and new data-directory readers during the finite exclusive phase. Keep status, cancellation, and window/process controls available.
3. Wait for accepted operations to release leases. Permit accepted evaluation requests to persist their final results. Cancellation is not completion. The proposed default does not cancel evaluations automatically. If a selected drain deadline expires, abort before snapshot/publication and restore normal admission. Use an async wait or bounded worker that does not block the event loop needed for cancellation.
4. At count zero, create a uniquely owned staging directory and call `storage::snapshot_database` from a source connection. Copy intended non-DB content separately, excluding DB/WAL/SHM/journal artifacts and pointer authority. Never move the source. `switch` validates existing data without creating a replacement DB.
5. Read-only target validation checks SQLite integrity, PromptHub schema identity, and supported schema version. Do not initialize an unknown database during validation. Close target handles before promotion. Media/rule/backup/log sibling roots stay fixed.
6. Promote the complete target while retaining a rollback handle for the prior target. Validate final target before pointer publication. Retain the target backup until publication succeeds; pointer failure must restore the pre-call target as well as preserve source and old pointer.
7. Serialize a unique temporary pointer beside the stable pointer, flush and validate it, then use a tested same-directory replace operation. Do not truncate the prior pointer. Windows replacement semantics need a deterministic local test. No new dependency is proposed here.
8. After publication, transition to `PendingRestart` before releasing exclusive ownership. A destructor must never reopen writes after publication. Keep normal startup readiness true for successful path migration. Existing `data.getStatus` can expose active source/configured target and restart-required; runtime-path reporting remains the active source until restart.
9. During pending restart, R operations can read the old source through a read-only SQLite connection. W requests fail with existing `CONFLICT`. Do not toggle pooled `PRAGMA query_only` and return the altered connection to unrestricted use. `security.unlock` remains W because its v1 path writes; key lock, cancellation, status, and quit remain available.
10. Before-publication failure closes staging handles, restores the prior target, preserves exact old pointer bytes, and removes only this invocation's staging. Reopen admission only after rollback succeeds. On rollback failure, preserve the only complete backup and fail closed.

#### Bootstrap pointer collision

The approved authority is `<platform base>/data/data-path.json`, inside the default data directory. Whole-directory promotion onto that directory can remove or replace authority before final pointer publication. A return to default is therefore a required case. Snapshot copying currently includes every non-DB file, including `data-path.json` (`services/sync.rs:855-879`); recovery also copies whole trees (`services/data_path.rs:665-677`). Restored data must never overwrite pointer authority.

Before implementation, choose and approve one concrete contract:

- Preserve existing action support by using staged per-entry replacement for targets containing pointer authority. Keep the pointer in place until publication and retain complete target rollback information.
- Reject migrate/overwrite targets containing pointer authority while allowing a validated `switch` back to default. The implementation is smaller, but the accepted action behavior changes and needs explicit approval.

Do not relocate the pointer or sibling roots without reopening topology review. Recovery and backup restore must also preserve pointer authority when the active directory is default.

### Exact additional files

Approved files are enumerated at the child `prd.md:13-26`. The following 12 product files are outside that list.

| Added file under `src-tauri/src/commands/` | Change and reason |
| --- | --- |
| `evaluation.rs` | Lease-owning async context for run/matrix/retry; R-route classification. Raw pool clone bypass cannot be repaired in `conn` alone. |
| `sync.rs` | Lease filesystem/backup operations; exclusive restore; keep cancellation available. Direct connection opens and path operations bypass `conn`. |
| `media.rs` | Lease all persistent media writes and complete download futures. No DB connection exists to carry a lease. |
| `dashboard.rs` | Use `read_conn` for stats. |
| `prompt.rs` | Use `read_conn` for seven R commands; keep ten W commands under `conn`. |
| `prompt_type.rs` | Use `read_conn` for list. |
| `folder.rs` | Use `read_conn` for list. |
| `version.rs` | Use `read_conn` for history list. |
| `settings.rs` | Use `read_conn` for get; keep update under W. |
| `security.rs` | Use `read_conn` for status; keep unlock/password mutation under W. |
| `rules.rs` | Use `read_conn` for list/read; keep scan under W. |
| `portable.rs` | Use `read_conn` for preview; keep export/import under W. |

The nine R-only additions preserve a useful read-only interface. A smaller status-only shutdown can block every `conn` operation, but that makes library/settings reads unavailable. Do not substitute that behavior without an explicit decision.

Already approved changes remain: `state.rs` admission/drain; `commands/mod.rs` connection wrappers; `commands/window.rs` cache and settings-write gates; `services/data_path.rs` strict config/path validation, staging, and rollback; `commands/data_path.rs` exclusive orchestration; startup/lib bootstrap resolution; `services/sync.rs` snapshot reuse and pointer-preserving copy/restore.

No change to `services/evaluation.rs`, `services/media.rs`, `storage/snapshot.rs`, `Cargo.toml`, Runtime Bridge, schema, or wire types is required for the proposed leases. The shared snapshot helper already exists. Keep a read-only-connection helper in the approved command seam if needed. Any chosen new storage file/helper or OS-specific dependency requires a concrete added scope entry.

One documentation addition is appropriate: update `src-tauri/AGENTS.md:34-35` to name read/write admission. Coordinate that edit with the harness-documentation owner. The approved new cross-layer spec and backend code map must contain the complete contract. Preserve concurrent calendar/harness changes.

### Required tests

| Regression | Assertion | Placement |
| --- | --- | --- |
| Admission race | A barrier-controlled accepted operation is counted; a later W request fails with `CONFLICT` before any side effect. | Approved `state.rs` / `commands/mod.rs` tests |
| In-flight WAL write | Migration waits while an accepted writer commits a unique row. Target contains the row and passes integrity validation. Later writes fail. | Approved data-path command/integration tests |
| Async gap | Fake `ProviderAdapter` pauses with no connection checked out. Drain still waits; run/matrix/retry terminal rows reach target after release. Include cancellation finalization. | Added evaluation adapter tests plus approved handoff tests |
| Cancel / reused request ID | Registry removal/replacement does not release an operation lease or hide an old writer. | State and evaluation adapter tests |
| Filesystem writer | Accepted file-write completion drains; later media/cache/backup/export requests fail before opening outputs. | Approved command tests and added adapters |
| Exclusive replacement | Apply/recovery/restore cannot overlap; existing readers/backup/export handles drain before replacement. Windows handle errors preserve source and prior pointer. | Data-path and added sync adapter tests |
| Hidden writers | `rules.scan` and v1 `security.unlock` leave SQL unchanged when blocked. Copy remains readable; later usage increment is independently rejected. | Added adapters / command-seam tests |
| Read-only pending | Representative prompt/settings/history/evaluation reads and status succeed on the old source. All content writers fail. R connection cannot commit SQL. | Approved command tests and settings-store test |
| Snapshot failure | Inject failure after staging exists; source/WAL remain valid, prior target/pointer unchanged, staging owned by call removed, later W succeeds. | Approved data-path tests |
| Target validation | Corrupt/foreign/missing/unsupported target is rejected without initialization or fallback DB creation. | Approved data-path/startup tests |
| Pointer failure | Inject failure after promotion; restore exact old target/pointer and reopen W only after rollback. Reject partial JSON. | Approved data-path tests |
| Pointer collision | Apply external path, restart, return to default, restart; copied config never becomes authority. Test approved overlap behavior for restore/recovery. | Existing data-path/runtime-path integration tests |
| Topology | Same/source-ancestor/source-descendant/symlink aliases cause no recursion or source damage; sibling roots stay fixed. | Existing property/integration tests |
| Startup safety | Missing config keeps default. Invalid/relative/unreadable/unavailable config leaves ready false without replacement DB. Path reports agree. Platform-base failure does not fall back to `.`. | Startup/runtime-path tests |
| Cleanup / rollback failure | Lease release on acquire/service failure, cancellation, and unwinding; no mutex held across provider await; failed rollback keeps admission closed and evidence intact. | State, common command, data-path tests |

Use barriers/channels, not sleep-only scheduling. No real provider calls, credentials, user data, or native sessions belong in these regressions.

Keep every approved gate: focused Rust data-path/startup/window tests; WAL/drain/failure regressions; `just fmt-check`; `just clippy`; `just test-rust`; `npx vitest run src/features/settings/settingsStore.test.ts`; `just build`; `just test`; and `just ci`. Run from repository root. T08 owns isolated native restart acceptance. Source/synthetic evidence does not close native Windows handle or actual restart behavior. **No tests were run for this research-only increment.** Existing parent receipts remain unchanged.

### Files found and related specifications

| File | Purpose |
| --- | --- |
| `src-tauri/src/lib.rs` | Startup integration and authoritative handler registry. |
| `src-tauri/src/state.rs` | Ready, pool, cancellation registry; proposed admission owner. |
| `src-tauri/src/commands/mod.rs` | Current common connection seam. |
| Command adapters in the inventory | All read, write, async, and exclusive entry points. |
| `src-tauri/src/services/data_path.rs` | Runtime roots, config, path apply/recovery, staged copy. |
| `src-tauri/src/services/sync.rs` | Backup connection, export, snapshot, restore. |
| `src-tauri/src/storage/snapshot.rs` | Existing online SQLite backup implementation. |
| `src-tauri/src/storage/mod.rs` | Pool PRAGMAs, migrations, schema version 8. |
| `src-tauri/src/services/{evaluation,security,rules,portable,prompt,media,window}.rs` | Late writes, hidden writers, filesystem effects, read-only exceptions. |
| `src-tauri/AGENTS.md`, `src-tauri/code_map.md` | Backend architecture, source routing, checks. |
| `.trellis/spec/cross-layer/prompt-evaluation-loop.md` | Run persistence, cancellation, encryption lock ordering. |
| `.trellis/spec/cross-layer/prompt-library-foundations.md` | Migration/import transactions, copy/usage split, private data. |
| `.trellis/spec/cross-layer/window-close-tray.md` | Persisted close action and process/window controls. |
| Child `prd.md`, `design.md`, `implement.md` | Scope, pointer/topology, mandatory handoff gate, AC6-AC8, required checks. |

External references and versions: no external documentation was needed for the observed call graph. Local manifest requirements are `rusqlite = 0.37` with backup/bundled, `r2d2 = 0.8`, `r2d2_sqlite = 0.31`, and `tokio = 1` (`src-tauri/Cargo.toml:35-42`). These are requirements, not freshly resolved or current upstream versions. The backup description is grounded in the existing helper source.

## Caveats / Not Found

- Revised approval is required for the 12 added product files, the proposed backend instruction update, and the selected bootstrap-pointer collision behavior. No researcher action starts T05.
- Select the drain deadline explicitly. Recommended behavior: preserve accepted operations, abort an overlong handoff before publication, and restore admission. Do not silently cancel accepted evaluations.
- Keep unlock classified W unless separately approved. A v2-only read-only unlock branch would need additional service design.
- Decide recovery/restore success status while the former pool is closed. Preserve current wire contracts; a new frontend state or payload requires scope review.
- Reported-error rollback does not establish crash/power-loss atomicity across directory promotion and pointer publication. Do not claim a multi-file durable transaction from a rename alone.
- Another process can hold or change a directory outside `AppState`. Application single-instance behavior is not an arbitrary external-writer lock. Multi-process target locking is not designed or approved here.
- Sibling roots remain fixed. Persistent media/rule/backup content writes participate in pending read-only behavior; diagnostic logs and unrelated OS state do not. Updater install/process termination remain outside the content-lease claim.
- `CONTEXT.md` and `.trellis/spec/backend/` were not found at the queried root paths. Backend instructions, code maps, source, and existing cross-layer specs supplied applicable contracts. No missing context file was created.
- This increment changed only this report. It ran no native session, live-data migration, credentialed request, updater operation, code edit, Git operation, or task lifecycle command.
