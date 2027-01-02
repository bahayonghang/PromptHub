# Prompt Library Foundations

## Scenario: Evolving and transporting the prompt library

### 1. Scope / Trigger

Use this contract when changing prompt persistence, search reachability,
revision history, portable bundles, or private prompt fields. These features
cross SQLite storage, Rust services, typed operations and the GPUI workbench.
For the narrower skill surface, see [helper dispatch](./data-path-startup.md#local-desktop-helper).

### 2. Signatures

The desktop calls `crates/core/src/commands/` directly. These signatures
show the success type; failures are `AppError`.

```text
prompt_counts(&AppState) -> PromptCounts
prompt_search(SearchQuery, &AppState) -> PromptPage
prompt_update_fields_at(&str, PromptUpdate, EditorGuard, AuthorizationSnapshot, &AppState) -> Prompt
prompt_duplicate_at(String, Option<String>, AuthorizationSnapshot, &AppState) -> Prompt
prompt_trash_at(String, AuthorizationSnapshot, &AppState) -> ()
prompt_restore_at(String, AuthorizationSnapshot, &AppState) -> ()
prompt_delete_permanent_at(String, AuthorizationSnapshot, &AppState) -> ()
prompt_empty_trash_at(AuthorizationSnapshot, &AppState) -> u64
prompt_trash_search(TrashSearchQuery, &AppState) -> PromptPage
prompt_trash_get_at(String, AuthorizationSnapshot, &AppState) -> TrashPromptDetail
prompt_batch_at(&BTreeMap<String, i64>, BatchChange, AuthorizationSnapshot, &AppState) -> ()
prompt_type_list(&AppState) -> Vec<PromptTypeDefinition>
prompt_type_create(PromptTypeCreate, &AppState) -> PromptTypeDefinition
prompt_version_list(String, &AppState) -> Vec<PromptVersion>
prompt_version_create_at(&str, String, i64, AuthorizationSnapshot, &AppState) -> Prompt
prompt_version_rollback_at(&str, i64, i64, AuthorizationSnapshot, &AppState) -> Prompt
prompt_bundle_export(Option<String>, &AppState) -> PortableExportResult
prepare_bundle(PathBuf, &AppState) -> PreparedBundle
apply_bundle(PreparedBundle, ImportConflictPolicy, &AppState) -> PortableImportResult
```

Named snapshots require a nonblank note. Snapshot and restore take the
expected head version and return the new head without a second read. Restore
also takes the selected older version. Show conflicts instead of applying a
stale decision. For clipboard preparation and usage see the next scenario.

`PromptTypeDefinition` contains `id`, `name`, `base_kind` and `created_at`.
The base kind is text, image or video. Prompt create/update pairs
`prompt_type` with the optional `type_definition_id`. Preserve their
camelCase names in serialized records.

SQLite evolution is owned by `storage::CURRENT_SCHEMA_VERSION`, the ordered
`MIGRATIONS` list, and `PRAGMA user_version`. Version 1 adopts the legacy
desktop schema, version 2 expands immutable prompt revisions, and version 3
adds private flags to prompts and revisions. Version 4 adds chat/evaluation
storage. Version 5 adds immutable type definitions, optional links from
prompts to definitions, and type snapshots on revisions. Version 6 adds prompt
references. Version 7 removes orphaned evaluation records and adds cascading
relationships for labels, prompt runs, matrices and cells. Version 8 adds
`prompt_usage_events` for the [Dashboard usage trend](./dashboard-stats.md).
Version 9 adds nullable `prompts.deleted_at INTEGER` and
`idx_prompts_deleted_at` to support soft-delete Trash lifecycle without
removing active rows, revisions, folder assignments, or reference edges.
Version 10 adds public `agents TEXT NOT NULL DEFAULT '[]'` and
`models TEXT NOT NULL DEFAULT '[]'` JSON-array columns to both `prompts` and
`prompt_versions`, explicitly drops and recreates the 7-column external-content
FTS5 virtual table (`prompts_fts`: `title`, `description`, `system_prompt`,
`user_prompt`, `tags`, `agents`, `models`) with updated `INSERT`/`UPDATE`/
`DELETE` sync triggers (extending `UPDATE`'s `WHEN` guard to include `agents`
and `models`), and unconditionally repopulates active non-private rows during
the transactional v9-to-v10 migration (after the mandatory startup safety
backup) so populated v9 databases whose 5-column docsize already matched active
public row counts never retain a stale virtual table.

### 3. Contracts

- `SearchQuery` defaults to latest update first, limit 50, offset 0, and
  supports optional `agents`, `models`, `unassigned_agents`, and
  `unassigned_models` classification filters. Multiple values within `agents`
  or within `models` evaluate as case-insensitive disjunctive OR, while
  different dimensions (keyword, Favorites, folder, tags, agents, models)
  combine as conjunctive AND. Pairing `unassigned_agents = Some(true)` with
  non-empty `agents` (or `unassigned_models = Some(true)` with non-empty
  `models`) fails with `VALIDATION`. Cards omit system, user and message
  bodies while exposing public `tags`, `agents`, and `models`. Keep filtered
  no-match results distinct from an empty library and offer a way to clear
  filters.
- `crates/core/src/services/classification.rs` owns the single shared
  normalization policy for **Target Agents** and **Target Models** across
  prompt write paths, counts, search, batch updates, and helper mutations:
  trim whitespace, drop empty entries, and deduplicate case-insensitively while
  preserving canonical preset casing (`TARGET_AGENT_PRESETS`,
  `TARGET_MODEL_PRESETS`) or first-seen casing. Free-form `tags` strictly
  remain trim-only and exact case-sensitive across storage, search, helper, and
  both desktop editor tabs (`Content` and `Metadata`).
- `PromptCounts` aggregates live frequency maps (`agents`, `models`) over
  active non-deleted prompts using case-insensitive canonical keys alongside
  `unassigned_agents` and `unassigned_models` totals.
- `PromptPage` contains `items`, `total`, `limit`, `offset`, and `has_more`.
  Count and fetch use one SQLite read snapshot per page. A concurrent write
  appears on refresh, never between the count and the rows. Ordering uses
  prompt id ascending as a stable secondary key in both sort directions.
- Helper `protocolVersion: 1` stays backward-compatible across `create`,
  `search`, `get`, `tags.add`, `tags.set`, `classification.add`, and
  `classification.set`. Helper `search` applies
  `is_private = 0 AND deleted_at IS NULL` before counting, ordering and paging
  the result; it reuses 7-column FTS, exact conjunctive tag filters,
  within-dimension OR `agents`/`models` filters, cross-dimension AND semantics,
  and mutually exclusive `unassignedAgents`/`unassignedModels` filters
  (`VALIDATION` when paired with specific values), returning `id`, `title`,
  `tags`, `agents`, `models` and `currentVersion` for each item. Helper
  `classification.add` and `classification.set` are registered in mutation
  admission (single-writer lock / offline-writer selection and exit code `2` /
  `outcomeUnknown` if writing the output receipt fails after a committed write):
  `classification.set` uses strict tri-state semantics per dimension (omitted
  key preserves existing values, `[]` clears, non-empty array replaces with
  normalized values; explicit JSON `null` or omitting both dimensions returns
  `VALIDATION`, requires `expectedVersion` optimistic concurrency, and appends
  one revision only on meaningful change); `classification.add` likewise
  rejects `null` or neither dimension with `VALIDATION`.
  Desktop `prompt_search` presents private cards according to the lock state.
  Invalidate superseded queries and return focus by identity, not row index.
  Batch changes act on an explicit nonempty map of IDs to captured versions,
  never on whatever a refreshed query happens to return.
- Active rows satisfy `deleted_at IS NULL`; trashed rows satisfy
  `deleted_at IS NOT NULL`. 7-column FTS rebuild and sync triggers include only
  `is_private = 0 AND deleted_at IS NULL`, indexing `title`, `description`,
  `system_prompt`, `user_prompt`, `tags`, `agents`, and `models`, removing
  trashed prompts on soft delete, and re-indexing public prompts on restore or
  classification-only updates.
- `prompt_trash_search` runs under one SQLite read snapshot with
  `deleted_at IS NOT NULL`, sorting by `deleted_at`/title/updated/created with
  `id ASC` tie-breaking. Keyword filtering uses non-FTS case-insensitive
  substring matching over title, unlocked description, tags, and public
  `agents` and `models`; locked private descriptions are redacted before
  matching so ciphertext or plaintext is never probed.
- `prompt_trash_get_at` returns read-only `TrashPromptDetail` with
  `deleted_at`, surviving `folder_name`, public `agents` and `models`, and
  locked-state redaction.
  `prompt_trash_at`, `prompt_restore_at`, `prompt_delete_permanent_at`,
  `prompt_empty_trash_at`, and `prompt_batch_at` (`Move`, `AddTags`,
  `SetClassification`, `Trash`, `Restore`, `PermanentDelete`) run in
  `IMMEDIATE` transactions and reject any locked private member atomically with
  `UNAUTHORIZED` without partial writes or silently dropping IDs.
  `BatchChange::SetClassification` supports per-dimension `Add` or `Replace`
  mutations with normalization and rejects empty/no-op requests with
  `VALIDATION`. `prompt_empty_trash_at` checks every trashed row globally
  (never just the filtered page) and deletes all revision history only when
  unlocked or free of private rows.
- `prompt_duplicate_at` accepts an optional custom title, trims it, rejects
  blank titles with `VALIDATION`, preserves public `tags`/`agents`/`models`,
  private ciphertext, and outgoing reference edges by target ID, and starts a
  new revision history.
- In the desktop, Prompt Context Menus cover Active Library and Trash across
  List and Grid: single menus on normal mode and **unchecked** Multi-select
  items (preserving batch selections, including off-page checks, via
  `TargetScope::Single` for Active `Move`/`AddTags`/`SetClassification` and
  single Trash `Restore`/`Permanent Delete`), and count-labeled batch menus on
  **checked** Multi-select items (even when opened on a checked locked private
  prompt) routed to version-checked atomic `prompt_batch_at`. Single Trash from
  the editor or context menu issues a `TrashReceipt`-bound Undo toast dismissed
  and suppressed on authorization change. Confirmed Duplicate selects/focuses
  in-view results and leaves out-of-view queries untouched with a one-click
  `Open` notice.
- Helper `get` uses the same non-private active scope regardless of desktop
  lock state. Private, trashed and absent IDs return the same `NOT_FOUND`. A
  successful read returns the stored system/user text, ordered messages,
  `tags`, `agents`, `models` and `currentVersion` with literal references and
  placeholders. Reads leave usage and revision history unchanged.
- `PromptVersion` snapshots title, description, type, system/user prompts,
  ordered messages, variables, tags, agents, models, folder, media references,
  favorite/pinned/private flags, source, notes, AI response, provenance, parent
  revision, and timestamp; `diff_revisions` computes structured field diffs
  including `agents` and `models`, and rollback restores them faithfully.
- Custom prompt types are organizational metadata only. `prompt_type` remains
  the authoritative execution format; a referenced definition must have the
  same `base_kind`. Built-in Text/Image/Video choices use a null definition id.
- Type names are trimmed, limited to 100 Unicode scalar values, and unique by
  trimmed lowercase normalization. Definitions are immutable and create-only.
  Missing ids return `NOT_FOUND`; id/base mismatches return `VALIDATION` before
  any Prompt write; normalized duplicates return `CONFLICT`.
- Revisions store the definition id plus immutable name/base metadata. Rollback,
  duplicate, batch snapshots, locked private DTOs, and evaluation rendering
  preserve this metadata while evaluation continues to consume the base kind.
- Meaningful saves append one revision in the same transaction. No-op saves
  append none. Rollback appends a revision with `sourceAction=rollback` and
  never rewrites or deletes history.
- A prompt bundle is a ZIP with exactly one `manifest.json`, format version 2,
  and optional `media/<safe-relative-path>` entries. The manifest contains
  prompts, revisions (with additive defaulted `agents` and `models` arrays on
  prompts and revisions so v1 and earlier v2 bundles remain fully importable),
  folders, referenced type definitions, and the declared media path list.
  Import still accepts version 1 bundles with no definitions.
- Bundle preview reports custom-type additions and normalized-name/base
  conflicts. Import reuses a same-name/same-base target definition and remaps
  references to its id. A same-name/different-base definition returns
  `CONFLICT` before backup or writes; prompt conflict policy never silently
  changes type semantics.
- `prepare_bundle` retains the inspected archive and authorization snapshot,
  not a key. Show summary counts; `apply_bundle` uses that prepared input,
  not a reopened path. Recheck access before staging and at commit without
  holding the encryption mutex across backup or staging.
- Import order is parse, validate, preview, private-key validation, safety
  backup, media staging, transactional database apply, media install, commit.
  Returned installation or commit errors roll back database writes. Track new
  files before fallible writes and preserve pre-existing media. If cleanup
  succeeds, remove staged/new files and child-owned directories. If cleanup
  fails, retain the original import error and log each exact residual path;
  do not claim deletion succeeded. Stage on the destination filesystem and
  commit SQLite only after media installation. Crash atomicity is separate scope.
- Conflict policy is `skip`, `duplicate`, or `replace`. Replace appends a new
  revision; it does not overwrite existing revision history.
- Private content includes description, system prompt, user prompt, message
  content, source, notes and last AI response. Use AES-256-GCM `ENC::` envelopes at rest,
  redact content while locked and exclude private prompts from FTS.
- Capture the access state and generation together with `AppState::authorization_snapshot`
  before starting a read. Use `publish_if_current` for the synchronous result swap.
  Lock, unlock and successful key replacement invalidate earlier results, even
  when the next observed state is unlocked. A subscription reports owned
  snapshots, not keys or a borrow that could prevent revocation.
- The editor passes its authorization snapshot to `prompt_create_at`,
  `prompt_update_fields_at`, `prompt_duplicate_at` and `prompt_delete_at`.
  Check it after acquiring the connection and before writing. A later
  unlock cannot authorize a queued private edit, even a title-only change.
  `EditorGuard.previous_tags`, `previous_agents`, and `previous_models`
  accompany only explicit tag or classification replacements, rejecting
  concurrent external edits on those dimensions with `CONFLICT`
  (`field: "tags" | "agents" | "models"`).
  Use `clear_folder` for removal, not alongside a destination folder ID.
  Omitted fields preserve concurrent changes; retain edits made during save
  when merging the receipt. See `native/tests/editor.rs` and
  `crates/core/tests/typed_operations.rs`.
- Encrypted private bundles are key-bound. Import requires the library to be
  unlocked with the same derived key that encrypted every private prompt and
  revision. A different key fails before backup or writes.

### 4. Validation & Error Matrix

| Condition | Error / behavior |
|-----------|------------------|
| Search limit outside `1..=100` | Clamp to the supported range |
| Migration sequence skips a version | `INTERNAL`; do not advance `user_version` |
| Existing database needs migration but backup fails | `IO`; do not migrate |
| Revision note exceeds 1000 characters | `VALIDATION`; append nothing |
| Type name empty/over 100 chars or base kind unknown | `VALIDATION`; create nothing |
| Type name duplicates after trim/lowercase | `CONFLICT`; create nothing |
| Definition id is missing | `NOT_FOUND`; Prompt unchanged |
| Definition base differs from `promptType` | `VALIDATION`; Prompt unchanged |
| Bundle version is outside `1..=2` | `VALIDATION`; write nothing |
| Bundle type name exists with another base kind | Preview conflict; import `CONFLICT` before backup |
| Duplicate/empty ids, missing references, folder cycle | `VALIDATION`; write nothing |
| Absolute or traversal media path | `VALIDATION`; never extract it |
| Declared media is absent or existing media bytes conflict | `VALIDATION`; rollback and clean staging |
| Media ancestor collision or later/partial write failure | `IO`; database rollback; preserve old media and clean owned files |
| SQLite commit fails | Original database error; rollback and clean new media |
| Cleanup also fails | Original error retained; exact new residue logged; old media preserved |
| Private field is plaintext in a private bundle | `VALIDATION`; write nothing |
| Private bundle is locked or uses another key | `UNAUTHORIZED`; no backup or writes |
| Private prompt is read while locked | Return metadata with `isLocked=true` and redacted content |
| `security_set_master_password` when a verifier already exists | `CONFLICT`; verifier and `ENC::` rows unchanged. `set_initial_master_password` checks under the key-replacement lock. Re-key only through `security_change_master_password`. |
| Create or update private content while locked | `UNAUTHORIZED`; no Prompt write |
| Custom duplicate title is empty or whitespace | `VALIDATION`; clone nothing |
| Move/AddTags targets a trashed prompt | `NOT_FOUND`; rollback batch |
| Trash target is already trashed, or Restore/PermanentDelete targets an active prompt | `CONFLICT`; rollback transaction |
| Batch Move/AddTags/SetClassification/Trash/Restore/PermanentDelete or Empty Trash hits a locked private prompt | `UNAUTHORIZED`; rollback transaction and keep all checked IDs |
| Search pairs `unassignedAgents=true` with non-empty `agents` (or same for models) | `VALIDATION`; run no query |
| Helper `classification.add`/`classification.set` omits both dimensions or passes JSON `null` | `VALIDATION`; write nothing |
| Helper `classification.set` receives stale `expectedVersion`, or editor saves stale modified `agents`/`models` | `CONFLICT`; write nothing |
| Helper mutation commits but output receipt write fails | Exit code `2` (`outcomeUnknown`); do not retry blindly |

### 5. Good / Base / Bad Cases

- Good: page through 250 prompts with a stable sort and observe every id once;
  create a Storyboard/image type, edit a prompt, diff the new revision, then
  rollback and retain both the custom name and image execution behavior.
- Base: export/import an empty or public-only library. Repeated preview is
  read-only; reopening must not duplicate revisions. A version 1 bundle and a
  built-in prompt with a null definition id retain their original behavior.
- Bad: import a ZIP containing `../escape`, a cyclic folder tree, mismatched
  media bytes, a missing/mismatched type definition, plaintext private fields,
  or ciphertext from another key. The original database and media remain
  unchanged.

### 6. Tests Required

- Storage: current-schema upgrade (including populated v9-to-v10 with an
  already-synchronized 5-column FTS5 docsize asserting 7-column FTS recreate
  and sync triggers), repeated startup, backup precondition, and
  injected migration failure asserting data plus `user_version` are preserved;
  v4 to v5 must leave legacy Prompt/Revision values unchanged and refs null.
- Search & Classification: a 250-row fixture asserting total, window
  boundaries, unique ids, and reachability after create/update/delete; shared
  trim + case-insensitive Agent/Model normalization vs exact case-sensitive
  `tags`; within-dimension OR + cross-dimension AND + mutually exclusive
  `Unassigned` queries; live `PromptCounts` aggregation; 7-column FTS sync on
  classification-only updates; Trash public substring search over agents/models;
  `BatchChange::SetClassification` atomicity and locked-private rejection; and
  helper protocol v1 `create`/`search`/`get`/`classification.add`/
  `classification.set` over both IPC and offline execution (including exit code
  `2` on receipt-write failure after committed write).
- Revisions: full-field round trip (including `agents` and `models`), no-op
  save, monotonic numbering, structured diff, stale-head conflict and
  append-only rollback with provenance.
- Type definitions: trim/case uniqueness, all three base kinds, empty/overlong/
  unknown-base validation, missing-id and mismatch atomicity, duplicate/batch/
  private-lock metadata preservation, and evaluation rendering regression.
- Portable: Unicode and nested folders, revisions, media round trip, preview,
  all conflict policies, v1 compatibility, definition id remap/reuse/conflict,
  traversal rejection, media collision cleanup, and wrong-key private import
  before writes. Add deterministic ancestor collision, later-file failure,
  partial-write, real commit-failure and cleanup-failure cases. Assert prompt,
  revision and reference rows plus pre-existing file bytes remain unchanged;
  assert no new residue when cleanup succeeds and exact logged residue when
  unlink fails. Keep native import smoke as a separate acceptance boundary.
- Privacy: ciphertext-at-rest scans, locked redaction, FTS exclusion, unlock,
  atomic password re-key for prompts plus revisions, second
  `security_set_master_password` leaving the verifier unchanged, and locked
  create/update writing nothing.
- Desktop: delayed results after lock/unlock, concurrent helper tag and
  classification writes (`EditorGuard`), versioned multi-selection, and
  confirmation after archive replacement or authorization change. Also cover
  Schema v9/v10 FTS soft-delete/restore and 7-column sync, Trash non-FTS
  substring redaction over public classification, global `empty_trash`
  locked-private refusal, `TrashReceipt` Undo toast revocation, confirmed
  Duplicate in-view vs out-of-view behavior, Prompt Context Menus across
  Active/Trash single and Multi-select (including `Set Agents / Models…`
  cross-surface visibility, checked locked private atomic rejection, unchecked
  selection preservation, keyboard trigger, focus return, and revocation),
  Library Filter Bar popovers and orthogonal coexistence (`filter_bar.rs`),
  dual-semantic Classification Badges across themes/modes (`browsing/badges.rs`),
  and the redesigned Prompt Editor shell, flex-fill `editor-body`, inline
  Classification strip synced with Metadata (preserving exact case-sensitive
  tags), History Agent/Model diffs, and E2E journeys
  (`authoring/redesign.rs`, `authoring/classification_e2e.rs`).
  Run `just ci`; exercise export, preview and import separately with isolated
  data before claiming desktop coverage, and keep live Windows foreground
  system backdrop, D3D11 blur, and presented-frame checks marked `unverified`
  until manually replayed.

### 7. Wrong vs Correct

Wrong: reopen the file path on confirmation. The user may have reviewed a
different archive, or the library may have locked since preview.

Correct: pass the inspected `PreparedBundle` to `apply_bundle`. Validate
private envelopes with the admitted key before creating a safety backup,
staging media or starting the database transaction.

Wrong: parse a custom type name as a new executable modality.

Correct: resolve the definition and check its base kind in the same transaction
as the prompt mutation. Editor validation cannot change execution semantics.

## Scenario: Recording a clipboard copy as usage

### 1. Scope / Trigger

Use this contract when changing Prompt copy, clipboard write, the library
usage column, or `usage_count`. `native/src/copy/work.rs` prepares text and
handles the clipboard. `crates/core/src/commands/prompt_copy.rs` owns the
authorization check, admitted connection and independent usage transaction.

### 2. Signatures

```text
prepare(&AppState, AuthorizationSnapshot, &Source) -> Result<(Session, Definition), AppError>
Definition::render(self, &HashMap<String, String>) -> PromptCopy
Session::commit(self, &AppState, transfer) -> Result<Option<Result<PromptUsage, AppError>>, AppError>
```

The outer error means the transfer failed or was rejected. After transfer,
`None` means draft, `Some(Ok(usage))` carries the committed ID and count,
and `Some(Err(_))` means the clipboard succeeded but bookkeeping failed.

### 3. Contracts

- Scan system, user and Chat bodies for `@@Title with spaces@@` before
  shorthand `@@Title` through end of line. Empty titles and a trailing `@@`
  alone stay literal. Save resolved edges by ID so target renames do not
  break them. No partial public-only backfill: older bodies, including
  encrypted private content, acquire edges when saved.
- For `Source::Saved`, read the prompt, variables and stored reference edges
  in one SQLite snapshot. Expand references to depth 3 before substituting
  variables once. Preserve literal tokens for cycles, missing, ambiguous,
  locked and too-deep targets. Report distinct reasons without titles or
  prompt text. `Source::Draft` has no stored edges or usage. A dirty preview
  can show a draft, but Copy for an existing ID uses the saved prompt.
- Include undeclared placeholders introduced by expansion. Names use ASCII
  letters, digits, `_`, `.` and `-`. Preserve explicit optional declarations.
  Use defaults for absent values; ask for missing required values. Drop the
  session before waiting for input and prepare afresh after submission.
- Without messages, copy user text alone or `[System]` and `[User]` sections
  if system text is nonblank. Join Chat messages in order with blank lines;
  label each role unless all messages are user messages.
- Stage the payload outside the key mutex. Recheck cancellation and the
  admitted authorization at final transfer. On Windows only a successful
  `SetClipboardData` counts. Keep the lease through usage recording.
- After one successful saved transfer, `prompt::increment_usage` updates
  `usage_count` with `RETURNING` and inserts one UUID/timestamp event in
  the same transaction. Leave `updated_at`, revisions and search untouched.
  `Feedback` tracks per-ID counts and a replaceable copy notice independent
  of save feedback. A previous dismissal cannot clear a newer notice.

### 4. Validation & Error Matrix

| Condition | Behavior |
|-----------|----------|
| Locked private source or stale access | `UNAUTHORIZED`; no transfer or increment |
| Embedded NUL, cancelled request, staging or transfer failure | No increment; do not report success |
| ID gone at increment | `NOT_FOUND`; no event |
| Pending restart | A read-only copy can succeed; recording usage returns `CONFLICT` |
| Increment or event insertion fails | Roll back both database changes; keep copy success with a usage warning |

### 5. Good / Base / Bad Cases

- Good: two successful copies advance 0 → 1 → 2 without changing edit time.
- Base: a new draft writes only the clipboard.
- Bad: preview, cancellation or clipboard denial increments a saved prompt.

### 6. Tests Required

Use `native/tests/copy.rs` and the core service tests. Cover required values,
reference warnings, saved-ID expansion after fill, lock followed by immediate
unlock between staging and transfer, repeated activation, missing IDs,
transaction rollback and an old timeout racing a new notice. Exercise
keyboard Copy (`mod+enter`) only outside composition and modal decisions.

### 7. Wrong vs Correct

Wrong: increment during expansion or save the prompt to record usage.
Correct: give `Session::commit` the final transfer and report transfer and
usage outcomes separately. A failed event insert cannot undo the clipboard.
