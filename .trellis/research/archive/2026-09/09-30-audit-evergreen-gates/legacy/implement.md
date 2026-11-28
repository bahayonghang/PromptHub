# T07: Evergreen verification gates: implementation plan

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

- `python -X utf8 -m unittest discover -s .trellis/scripts/tests`
- `python scripts/check-harness-contracts.py`
- `node scripts/test-dashboard-timezones.mjs if introduced`
- `actionlint`
- `npm audit --json`
- `cargo audit --file src-tauri/Cargo.lock --json`
- `just ci`

## Dependency Gate

T01/T02/T03/T06 precede final gate integration; final product gate also follows T04/T05.

## Stop Conditions

No push, PR creation, hosted dispatch or app automation is authorized. No silent audit exceptions. No lowered threshold, deleted failure test, suppressed advisory or substituted evidence boundary counts as success.
