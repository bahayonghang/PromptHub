# Delivery isolation and preliminary T05 review

Date: 2026-09-30. Role: independent trellis-check. Product source remained
read-only while the T05 and dependency owners were active. Only uniquely named
review evidence under the parent execution directory was written. This report
does not replace the final T05 acceptance review.

## T01/T06 delivery isolation: PASS

The reviewer inspected delivery-repair.diff, the task-only adapter patch,
runtime-boundary-check.py, both changed test files and the updated guide/spec.
The reviewer reran the 35-method suite against both boundaries independently:

| Boundary | Methods | Failures / errors | Exit |
| --- | ---: | ---: | ---: |
| Current local beta.4 runtime | 35 | 0 / 0 | 0 |
| HEAD beta.3 plus task-only adapter and current task tests | 35 | 0 / 0 | 0 |

Evidence: review-delivery-isolation-20260930/delivery-after-metadata.json and
the two corresponding runtime text receipts. The test overlays retain the
recorded SHA256 values. No workspace runtime file or index was replaced.

The parent task-only patch was also applied to the HEAD adapter in a separate
temporary Git repository. The normalized result and AST match the independently
tested adapter exactly, SHA256
e75ef46364bdb1a8bb34f775e98742027ab3a174caa6eac0b4784946f1f61258.
The patch has no DSH support. An initial byte comparison detected CRLF output
from inherited core.autocrlf=true. The retained normalized comparison explains
the difference; no patch defect was found. See patch-verification.json and
patch-verification-normalized.json in the same review directory.

Coverage remains within the five approved harnesses:

- Exact Grok/Kimi false, true and default permission arrays remain.
- Both exact Grok resume IDs and unrelated committed-platform arrays remain.
- All five canonical IDs retain required manifest, dispatch and task guards.
- Codex default/auto/sub-agent/inline behavior remains explicit.
- Raw heading-only negative fixtures, marker balancing and hook/pull context
  distinctions remain. Current beta.4 alias removal would still lose required
  content and fail those assertions.
- The two DSH arrays and fixed resolver-label representation were removed
  because those details belong to the separate scaffold update. Their removal
  does not remove an approved five-harness behavior assertion.

HEAD already contains conditional false paths and exact Grok resume. The
task-only adapter patch therefore changes the Grok true-path token and current
policy documentation without bundling the unrelated beta.4 regression/update.
Guide/spec text now separates the committed beta.3 workflow from local beta.4
observations. Native model/approval behavior remains unverified.

## T05 preliminary findings sent to the owner

Both findings were confirmed by the active implementation owner. Fixes and
tests remain owner work and require final review after settlement.

### P1: Published selection could be unusable on restart

At inspection, switch validation opened the target database read-only and
checked identity/integrity. Directory/database writability was not checked
before pointer publication. Startup later checked directory writability. A
readable but unwritable target could therefore be published before the next
startup rejected the target.

Owner action: add prepublication and bootstrap usability checks without
changing database bytes, and cover readonly/fault cases with exact old pointer
and target preservation. A native failure was not reproduced by this reviewer.

### P2: In-place restore/recovery lost pending status

At inspection, replace_active entered PendingRestart after restore/recovery,
but data.getStatus derived restartRequired only from the configured/active path
difference. In-place replacement can keep those paths equal and therefore
report false after returning a restart-required operation result.

Owner action: add a state-aware status helper and recovery/restore status tests
without adding wire fields. No native UI session was used by this reviewer.

## Other inspected boundaries

Admission and lease-count updates share one mutex. Condvar waiting releases the
mutex; command handoff runs in a blocking worker. Connection/pool owners precede
their leases in drop order. Evaluation run/matrix/retry contexts own leases
across provider awaits, and request generations prevent an older cleanup from
removing a reused request ID. Media download owns its lease across the awaited
filesystem completion.

Promotion retains old target entries until final publication, preserves the
root data-path.json, and uses the shared online SQLite snapshot. Rollback
failure retains exact recovery paths and closes admission. These observations
are source review of work in progress. They are not final acceptance of the
whole T05 contract, tests, fault matrix, native restart or other platforms.

The reviewer did not run a shared Rust build or full product gate while product
owners were editing. Final supported just ci, specification updates, staging,
local commits and task lifecycle changes remain with the coordinator.
