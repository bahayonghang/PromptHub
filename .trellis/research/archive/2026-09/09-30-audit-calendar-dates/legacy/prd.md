# T02: Calendar labels and timestamp conversion

## Goal

Calendar labels and timestamp conversion. Parent requirements: R2, R3, R5. Priority: P1.

## Confirmed Finding

dates.test.ts:23 fails in America/Chicago and passes in UTC and Asia/Shanghai.

## Scope

- `src/features/dashboard/dates.ts`
- `src/features/dashboard/dates.test.ts`
- `.trellis/spec/cross-layer/dashboard-stats.md`

## Acceptance Criteria

- T02-AC1: Calendar labels remain unchanged in UTC, America/Chicago, and Asia/Shanghai.
- T02-AC2: ISO instants retain correct local dates at midnight, offset, and DST boundaries.
- T02-AC3: Malformed fallback and the full frontend build/test gate pass.

## Authorization and Exclusions

Keep this task in planning. Approval of the final parent plan is required before task.py start. Preserve pre-existing changes. No commit, archive, push, release, live credentials, or production data operation is included.

The production caller supplies ISO instants. Do not inflate the reproduced calendar-input bug into an unobserved production timestamp defect.
