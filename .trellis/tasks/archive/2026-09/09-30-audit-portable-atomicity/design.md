# T04: Portable import error atomicity: design

## Owning Boundary and Contract

Keep SQLite changes pending while staging/installing media. Stage on the destination filesystem, record all newly created files before a fallible write can leave residue, and preserve pre-existing media. Commit SQLite after installation. On installation/commit failure, roll back SQLite and clean only files created by this import. Retain the original failure and log cleanup failures. Preserve backups, duplicate/replace/skip, private content, revisions, references, and limits. Returned-error atomicity is in scope; crash atomicity requires a separate durable protocol.

## Dependencies

Independent source repair after approval; final combined gate is T07.

## Model and Harness Routing

Strong models plan and review every child. Codex and Claude Code are preferred for cross-layer source review and deterministic command evidence. Grok plan/explore can review contracts with explicit context; execution needs a shell-capable role. Kimi and OMP follow the local role declarations and static source described in harness-audit.md; native role/context acceptance remains UNVERIFIED. Select a cheaper model only after checking account availability and price.

A bounded worker may add approved synthetic fixtures. Strong execution owns rollback semantics.

## Compatibility and Rollback

Strong design/review owns transaction and filesystem ordering. No real backup/media operations or schema changes. Keep first-failure evidence. Revert only child-owned changes if needed; do not reset the working tree. Unapproved API, schema, trust, permission-default, or data-topology changes reopen review.
