# T02: Calendar labels and timestamp conversion: implementation plan

## Order

- [ ] Obtain explicit approval of the parent plan and this child scope.
- [ ] Complete the dependency and design gates below before task.py start.
- [ ] Confirm source, dirty baseline, nested instructions and first failures.
- [ ] Load curated context, then start through Trellis.
- [ ] Add required regressions and implement the approved scope.
- [ ] Run all checks and retain exit codes/logs.
- [ ] Obtain strong review of final diff, failures and evidence limits.
- [ ] Write approved contracts to project docs/specs with applicability.
- [ ] Return evidence to parent; do not commit/archive without authorization.

## Required Checks

- `npx vitest run src/features/dashboard/dates.test.ts under UTC, America/Chicago, Asia/Shanghai`
- `just build`
- `just test`

## Dependency Gate

Independent of T01; complete before T07 integration.

## Stop Conditions

The production caller supplies ISO instants. Do not inflate the reproduced calendar-input bug into an unobserved production timestamp defect. No lowered threshold, deleted failure test, suppressed advisory or substituted evidence boundary counts as success.
