# T05: Persisted data-directory startup resolution: design

## Owning Boundary and Contract

Use one stable bootstrap pointer under the platform app-data base, retaining default data/data-path.json for compatibility. Resolve the configured absolute data directory before storage readiness. Commands read/write that same pointer after subsequent switches; pointer authority must not follow the selected data directory. Keep targetPath as the directory containing prompthub.db. Preserve existing sibling media/rule/backup/log roots; moving those roots is separate scope. Missing config preserves the default. Invalid, relative, unreadable or unavailable configured targets cause structured startup failure with readiness false, without opening an unrelated default database. Preserve wire names and envelopes. A live migration handoff is a separate mandatory design gate inside this child: inventory every command/background path that can retain a pool connection or commit writes. Define an exclusive handoff lease at AppState and the common command/pool seam. Reject new mutations while the handoff is pending, let accepted writes drain, and suspend background writers; clearing ready or taking the pool alone is not evidence that outstanding connections drained. Create the target with a consistent SQLite backup after that boundary, preserving the source and WAL state; do not copy a live database with recursive filesystem copy. Validate the staged target before publishing the stable pointer. On success, keep writes blocked until restart while exposing pending-path/status information. On failure before publication, preserve the old pointer, restore normal operation, and remove only child-owned staging. Pointer publication failure must not adopt the target. The accepted behavioral proposal is a read-only pending-restart interval after successful migration, not continued writes to a stale source. If the write-path inventory requires files beyond this scope or a wire/API/schema change, stop and submit the concrete revised design for approval before implementation.

## Dependencies

The 2026-09-30 approved scope-amendment.md refines this design. Its recommended
pointer-preserving promotion is authoritative for the expanded operation gate,
30-second drain deadline, pending-restart reads and default-directory recovery.
The 128-handler inventory is in the parent research/t05-write-handoff-inventory.md.

Approve the minimal data-directory topology and read-only pending-restart behavior. Complete the handoff inventory/design review before task.py start; if that review expands scope, obtain a revised approval. Actual user path changes remain excluded.

## Model and Harness Routing

Strong models plan and review every child. Codex and Claude Code are preferred for cross-layer source review and deterministic command evidence. Grok plan/explore can review contracts with explicit context; execution needs a shell-capable role. Kimi and OMP follow the local role declarations and static source described in harness-audit.md; native role/context acceptance remains UNVERIFIED. Select a cheaper model only after checking account availability and price.

Fixture coverage only. Strong-model implementation owns bootstrap state and compatibility.

## Compatibility and Rollback

Do not operate on user data. Moving media or changing on-disk layout reopens scope review. Reuse existing fatal startup UI. Keep first-failure evidence. Revert only child-owned changes if needed; do not reset the working tree. Unapproved API, schema, trust, permission-default, or data-topology changes reopen review.
