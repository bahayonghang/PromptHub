# T05 scope amendment for approval

Date: 2026-09-30. Status: recommended scope explicitly approved.
User decision: "批准推荐方案：保留全部迁移操作并保护路径指针".
Implement the recommended pointer-preserving promotion and retain all migration
actions. The smaller behavior-restricting alternative below is not selected.

## Why the approved file list is insufficient

The completed inventory covers all 128 registered handlers. Evaluation retains
raw DbPool clones across awaits; image download writes after awaits; backup and
recovery bypass the common connection function. Clearing readiness or removing
the pool does not drain those operations. A startup-only change would enable
adoption of snapshots taken before accepted writes finish.

Evidence: ../09-30-evergreen-five-harness-audit/research/t05-write-handoff-inventory.md.
Main review confirmed the cloned pool, sync restore and pointer-location seams.

## Proposed added files

Add these files under src-tauri/src/commands/ to the existing child scope:

- evaluation.rs, sync.rs, media.rs: owned complete-operation leases and exclusive replacement participation.
- dashboard.rs, prompt.rs, prompt_type.rs, folder.rs, version.rs, settings.rs,
  security.rs, rules.rs, portable.rs: classify true readers and keep hidden
  writers under mutation admission.
- src-tauri/AGENTS.md: document the shared admission convention.

The existing scope already owns state.rs, commands/mod.rs, data_path/startup/
window/lib, services/data_path.rs and services/sync.rs, relevant tests and specs.
No new wire fields, error-code values, schema, dependency or moved sibling roots.

## Proposed behavior

1. AppState owns atomic operation admission, RAII lease counts and exclusive
   Running -> Quiescing -> PendingRestart transitions. Count the whole async
   evaluation/download operation including final persistence and cancellation.
2. The exclusive handoff rejects new content writes and waits at most 30 seconds
   for accepted work. Do not cancel accepted evaluations automatically. Timeout
   returns existing CONFLICT before copying or publication and restores operation.
   Use nonblocking async waiting or a dedicated blocking worker; never hold the
   gate, pool, encryption or request-registry mutex while waiting.
3. At drain, snapshot SQLite with the existing online-backup helper, then validate
   target identity/integrity/version. Exclude DB sidecars and bootstrap pointer
   from ordinary file copies. Reject overlapping source/target identities.
4. Preserve the stable authority at platform-default data/data-path.json. Use
   staged per-entry promotion for a target containing that pointer, including
   return-to-default migration and default-directory restore/recovery. Preserve
   exact pointer bytes until tested atomic same-directory file replacement.
   This is the recommended choice because existing migration actions stay usable.
5. Keep prior target rollback data until final pointer publication. Failure
   restores source, target and old pointer. Failed rollback remains closed with
   exact recovery evidence. Never reopen writes after successful publication.
6. Successful path selection keeps supported reads on the old source with readonly
   SQLite connections until restart, rejects all content mutations with CONFLICT,
   and exposes the pending selection through existing status fields.
7. Backup restore/recovery share the exclusive gate and retain their existing
   restart-required contract. Reopen a readonly pool for validated restored data
   where needed for the pending interval. If reopening fails, report structured
   startup/status failure and keep writes closed. Failure before replacement
   restores the old pool/admission only after safe rollback.
8. Startup resolves the stable pointer before any storage initialization. Bad
   configuration fails closed without a new unrelated default database. Preserve
   sibling media/rule/backup/log roots. No-config keeps the default layout.

## Smaller alternative that changes an action boundary

Reject migrate/overwrite targets containing pointer authority; allow a validated
switch back to the default directory. Restore/recovery still preserve the pointer.
This reduces promotion paths but changes accepted migrate/overwrite behavior.
Select this alternative explicitly if desired; do not silently substitute it.

## Required acceptance

Retain T05 AC1-AC8. Add barrier-controlled admission/WAL drain, async gaps and
cancel/reused-ID cases, full-operation filesystem writer drain, read-only pending
queries and blocked hidden writers, shared restore/recovery exclusivity, topology
aliases, return-to-default twice, target-validation/snapshot/pointer faults and
rollback-failure tests. Assert source, exact pointer bytes, prior target, readiness
and write admission for every error branch. No sleep-only race proof.

Run focused Rust data/startup/window/sync/evaluation tests, settings-store tests,
frontend build/test, Rust fmt/clippy/full tests and complete just ci under the
approved Node 22.23.3 / Rust 1.88.0. Actual native restart remains T08-C, unapproved.
No crash/power-loss or external-process locking guarantee is included.

## Approval choices

- Recommended: approve added files and pointer-preserving promotion, retaining all migration actions.
- Alternative: approve added files and explicit migrate/overwrite rejection for the pointer-containing default target.
- Defer T05; finish other approved repairs and retain this safety gate.
