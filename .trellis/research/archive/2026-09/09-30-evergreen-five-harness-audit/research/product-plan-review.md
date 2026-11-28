# Research: T04 and T05 product plan review

- Query: Review the portable-import and data-path-startup child plans for execution blockers, minimal scope, and evidence limits.
- Scope: Internal; the `prd.md`, `design.md`, and `implement.md` files in the two named children only.
- Date: 2026-09-30
- Active task: `.trellis/research/archive/2026-09/09-30-evergreen-five-harness-audit`

## Findings

### Review scope and verdict

Reviewed members, in order:

1. `.trellis/research/archive/2026-09/09-30-audit-portable-atomicity` (T04; planning according to the supplied dispatch and artifact approval gates).
2. `.trellis/research/archive/2026-09/09-30-audit-data-path-startup` (T05; planning according to the supplied dispatch and artifact approval gates).

**Return to planning: 1 blocking finding, 1 should-fix finding, and 1 evidence-handoff note.** This verdict applies to the artifact snapshot quoted below. The coordinator has announced a migration-handoff addition, but an announced addition does not close the missing mechanism until the artifacts contain the requirement, ordering, and test.

The review uses the claim and acceptance-clause traceability method in `trellis-plan-review`. The dispatch limits this pass to six planning files and permits output only under the parent research directory. Therefore the recursive task-metadata precheck, full parent-tree review, `.trellis/reviews` writer, implementation diff, and build/test execution are outside this pass. No planning artifact or product file was modified.

### TPR-01: Migration adoption has no consistent handoff mechanism

- Severity: Blocking.
- Task / affected task: `09-30-audit-data-path-startup`.
- Location: `prd.md:25` (T05-AC2); `design.md:5`; `implement.md:8-10,17-23`.
- Claim: Synthetic switch/migrate and restart will use the selected database, and the applied path will cease to be pending.
- Evidence: The design specifies stable pointer selection and startup readiness, but it does not specify how migrate produces a consistent database while the old application can still accept writes. The source evidence from `product-audit.md` is `src-tauri/src/services/data_path.rs:559,717,757-774` (raw recursive copy), `src-tauri/src/commands/data_path.rs:64-85` (the current apply path), and `src-tauri/src/services/sync.rs:843-898` (an existing SQLite snapshot pattern).
- Impact: Enabling the new startup reader can select a copy that omits writes accepted after copying. A live SQLite byte copy also does not establish a consistent snapshot. The plan currently provides no mechanism or test that makes the data-preservation inference true.
- Route: Keep configured-path adoption behind a reviewed handoff gate. The artifacts must define the snapshot boundary, admission of new writes, treatment of operations already in flight, pointer-publication order, and behavior until restart. Alternatively, split safe switch adoption from migrate and keep migrate unavailable until its separate approved handoff is complete. The coordinator chooses the route; this review does not rewrite the plan.

The minimum regression evidence is a deterministic synthetic schedule around the handoff: a previously accepted write, an operation in flight at quiescence, an attempted write after the gate closes, snapshot failure, and pointer-publication failure. Assert which database owns every accepted write and what readiness/configuration remain on failure. Ensure continued use or a second path change cannot reopen writes against a stale source before the intended restart.

The portable probe proved partial mutation after an import error. The data-path probe proved ignored configuration. Neither probe exercised concurrent migration or reproduced WAL corruption. The handoff finding is a plan-mechanism gap backed by source ordering, not a claimed observed corruption event.

### TPR-02: Cleanup success and cleanup failure have conflicting postconditions

- Severity: Should-fix.
- Task / affected task: `09-30-audit-portable-atomicity`.
- Location: `prd.md:19-20` (T04-AC2 and T04-AC3); `design.md:5`; `implement.md:18`.
- Claim: Commit failure removes newly installed media, while cleanup-error cases preserve the original error and identify residue.
- Evidence: T04-AC2 states removal without a condition. T04-AC3 and the design explicitly account for a cleanup failure. A deterministic commit-failure test followed by a failed remove operation cannot both remove that file and report the retained residue.
- Impact: The same intended fault-injection result can pass AC3 and fail AC2. The test author must invent an unstated exception or weaken a criterion.
- Route: State the postconditions separately for successful cleanup and failed cleanup. Keep database rollback, unchanged pre-existing media, original-error preservation, and non-success completion unconditional. Decide the narrow residue-reporting mechanism without expanding the public command envelope or promising impossible deletion after an OS refusal.

The repair need not add crash recovery or a durable import journal. T04 already excludes crash atomicity. Fault-injection cases should operate on synthetic paths and track only resources created by the current import.

### TPR-03: T04 lacks the explicit native acceptance handoff

- Severity: Note for completion planning.
- Task / affected task: `09-30-audit-portable-atomicity`.
- Location: `implement.md:15-25`; compare T05 `implement.md:23`.
- Claim: T04 lists portable service tests and the Rust gates, with a final combined gate owned by T07.
- Evidence: `.trellis/spec/cross-layer/prompt-library-foundations.md:146` requires `just ci` and an isolated native Tauri export/preview/import smoke. T05 explicitly names a T08 native restart handoff, while T04 does not name a corresponding native bundle handoff. The parent and T08 artifacts were not in this review scope.
- Impact: A completion report could treat Rust tests plus T07 as the whole T04 requirement unless the parent explicitly owns the remaining native gate. This does not block a scoped source implementation, but native acceptance must remain open.
- Route: Make T08 ownership of native export/preview/import explicit, or point to the parent clause that already assigns that gate. Keep synthetic service success and native acceptance as separate statuses.

### Acceptance-clause traceability

| Criterion | Mechanism in the reviewed design | Review result |
| --- | --- | --- |
| T04-AC1: parent/later-file collision; preserved database rows/history/references; preserved existing media | SQLite remains pending through media installation; cleanup owns only new files. | Mechanism present. Fault injection must reach the install path, beyond existing-leaf preflight. |
| T04-AC2: no committed import rows on commit error | Transaction remains uncommitted until media succeeds. | Mechanism present. |
| T04-AC2: every new media file removed on commit error | Cleanup runs after commit failure. | Conditional mechanism; conflicts with cleanup refusal in AC3. TPR-02. |
| T04-AC3: original failure retained; cleanup residue identified; no secrets | Preserve original error and log cleanup failures. | Mechanism present; specify bounded residue metadata in implementation tests. |
| T04-AC4: success and existing policies/privacy/limits preserved | Design explicitly preserves the listed paths and existing service tests remain required. | Mechanism present; no existing test deletion or weaker acceptance. |
| T05-AC1: default layout | Missing-config branch preserves defaults. | Mechanism present. |
| T05-AC2: selected target used; pending flag cleared | Resolve target before readiness; status and commands use one stable pointer. | Mechanism present for selection/status. |
| T05-AC2: migrate preserves the database through adoption | No snapshot/quiescence/restart protocol in the reviewed snapshot. | Missing mechanism. TPR-01. |
| T05-AC3: later switches survive subsequent restarts | Pointer authority remains under the platform app-data base. | Mechanism present. Pin the exact existing default anchor, then test second and third startup. |
| T05-AC4: invalid/unavailable target fails closed and preserves state | Validation precedes readiness and prevents fallback database opening. | Mechanism present. Include unreadable and relative targets as the design requires. |
| T05-AC5: storage/status/window reports agree; sibling roots unchanged | Construct selected paths once; commands share pointer authority; sibling roots remain fixed. | Mechanism present. No media/rule/backup/log migration is needed. |

## Files found

- `.trellis/tasks/09-30-audit-portable-atomicity/prd.md`: import requirements and four acceptance criteria.
- `.trellis/research/archive/2026-09/09-30-audit-portable-atomicity/design.md`: transaction/media ordering, rollback ownership, and crash exclusion.
- `.trellis/tasks/09-30-audit-portable-atomicity/implement.md`: planned regressions, Rust gates, and T07 dependency.
- `.trellis/tasks/09-30-audit-data-path-startup/prd.md`: startup selection requirements and five acceptance criteria.
- `.trellis/research/archive/2026-09/09-30-audit-data-path-startup/design.md`: stable bootstrap pointer and preserved sibling-root topology.
- `.trellis/tasks/09-30-audit-data-path-startup/implement.md`: startup/window checks and T08 native restart handoff.
- `research/product-audit.md`: prior source and synthetic-service evidence; historical Kimi skills-only routing was corrected during this pass. Current Kimi routing belongs to `research/harness-audit.md`.

## Related specs and sound parts

- T04's transaction/media sequence follows the intended import contract in `.trellis/spec/cross-layer/prompt-library-foundations.md:77-79`. The plan confines cleanup to new files and preserves existing private/policy behavior. Keep that scope.
- T04 expressly separates returned-error rollback from crash atomicity. No crash journal or new schema is necessary to repair the reproduced failure.
- T05 now fixes the selected path meaning as the directory containing `prompthub.db`. The existing sibling media/rule/backup/log roots remain unchanged. Keep that minimal topology contract.
- T05 preserves the missing-config default, forbids unrelated fallback databases on invalid configured targets, and reuses the existing fatal startup surface.
- Both children retain approval gates, strong-model design/review, bounded lower-cost fixture work, and no commit/archive or production-operation authority. No additional implementation consent is inferred from this review.

## External references

No new external reference or network request was needed. The review uses the six child artifacts and evidence already collected in this task. The installed trellis-plan-review method was read at `C:/Users/lyh/.agents/skills/trellis-plan-review/SKILL.md`, with its finding contract.

## Caveats / Not Found

- No new build, test, native session, real data-path operation, or product edit ran in this pass.
- The parent task, other children, metadata/backlinks, context manifests, and hosted/native completion evidence were outside the requested review scope. Their integration cannot be certified by this report.
- The coordinator announced a forthcoming migration-handoff gate. This snapshot report must be reconciled after that gate and the cleanup postconditions are written.
- This agent review is not an independent human second opinion. The report is an evidence-backed list of corrections, not approval to start either child.

## Current recheck: revised phased plan

- Date: 2026-09-30.
- Scope: Re-read T04 and T05 `prd.md`, `design.md`, and `implement.md`, plus the parent `design.md` and `implement.md`. No additional source exploration, build, test, native operation, or planning-file edit was performed.
- Current verdict: **Ready for user review as a phased plan. No remaining contradiction was found in the reviewed planning boundary. T05 is not implementation-start-ready.** The initial findings above remain as historical review evidence. The dispositions below supersede their open status for approval of the phased parent plan only.

| Initial finding | Current disposition | Revised evidence |
| --- | --- | --- |
| TPR-01: missing migration handoff mechanism | Addressed at the phased-planning boundary. A mandatory inventory and strong-reviewed handoff design now block `task.py start`. The inventory, concrete mutation seam, and runtime guarantees remain unproven and must be completed at that gate. | T05 `prd.md:35-37` adds AC6-AC8. T05 `design.md:5,9` requires ownership of accepted/in-flight/background writes, an exclusive lease, draining and rejection, consistent SQLite backup, target validation, pointer publication last, and blocked writes through pending restart. T05 `implement.md:6,24,32` orders and tests the gate. Parent `design.md:15` and `implement.md:11,44` preserve the same boundary. |
| TPR-02: contradictory cleanup postconditions | Closed in the revised artifacts. Complete removal is conditional on cleanup success. Failed cleanup retains the original failure and reports new residue while preserving existing media and rolling back database changes. | T04 `prd.md:19-20`; parent `design.md:14`. T04 `design.md:5` remains consistent with the split and keeps process-crash atomicity outside this child. |
| TPR-03: missing native import handoff | Closed as an ownership omission. Native validation remains open evidence, not a completed check. | T04 `implement.md:22` assigns isolated export/preview/import success and failure smoke to T08. Parent `implement.md:14,40,44` keeps native acceptance separate and requires the concrete environment/session plan. |

### Current acceptance trace for the new handoff clauses

- T05-AC6 now maps to an explicit pre-start inventory and review gate. The inventory must cover operations that retain pooled connections and background tasks; clearing readiness or taking the pool is expressly insufficient (`T05/design.md:5`).
- T05-AC7 now maps to the exclusive handoff boundary, writer drain, consistent backup, and rejection of subsequent mutations through restart. The implementation plan names synthetic WAL, in-flight/background writer, and post-handoff rejection regressions (`T05/implement.md:24`). These tests have not been written or run in this audit.
- T05-AC8 now maps to validating the staged target before pointer publication, preserving the source and old pointer on failure, restoring normal operation before publication, and removing only child-owned staging (`T05/design.md:5`). Pointer and recovery regression cases are listed at `T05/implement.md:24`.

### Scope and remaining gates

The parent pins the bootstrap authority to the platform-default `data/data-path.json` (`parent/design.md:15`). T05 keeps `targetPath` as the directory containing `prompthub.db`; media, rule, backup, and log roots remain unchanged. The revised plan does not authorize a full runtime-topology migration.

The reviewed artifacts explicitly allow the handoff inventory to reveal a larger mutation boundary. Expanded file/API/schema scope must return for revised approval before implementation (`T05/design.md:5,9`; `parent/implement.md:44`). The parent therefore proposes a bounded planning phase followed by a conditional implementation phase. The unresolved inventory is visible and start-blocking; it is not presented as completed design work.

T04's Rust regressions and T05's cross-boundary `just ci` remain required. T08 owns separate native evidence. The parent forbids full acceptance while required native controls remain open (`parent/implement.md:40`). No service-level or resolver probe has been promoted to a native or concurrency PASS by this recheck.

No further change to the reviewed planning boundary is requested by this pass. User approval, the concrete T05 handoff review, scoped implementation, required test results, and native acceptance remain separate future events.
