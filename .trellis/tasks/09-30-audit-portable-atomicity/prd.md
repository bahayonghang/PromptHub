# T04: Portable import error atomicity

## Goal

Portable import error atomicity. Parent requirements: R1, R3, R5. Priority: P1.

## Confirmed Finding

A real service API probe returns IO on blocked/image.png but changes prompt count from 0 to 1. The database commits before media installation.

## Scope

- `src-tauri/src/services/portable.rs`
- `.trellis/spec/cross-layer/prompt-library-foundations.md`

## Acceptance Criteria

- T04-AC1: Parent-file and later-file collisions preserve rows, revisions, references, and existing media.
- T04-AC2: Commit failure rolls back imported database changes. When cleanup succeeds, all newly installed media are removed.
- T04-AC3: When cleanup itself fails, preserve the original import/commit error, roll back the database, preserve existing media, and log exact new residue for recovery. Do not promise successful deletion under an injected unlink failure.
- T04-AC4: Existing successful, duplicate, replace, skip, private, and size-limit cases pass.

## Authorization and Exclusions

Keep this task in planning. Approval of the final parent plan is required before task.py start. Preserve pre-existing changes. No commit, archive, push, release, live credentials, or production data operation is included.

Strong design/review owns transaction and filesystem ordering. No real backup/media operations or schema changes.
