# T01: Harness permission and named-session contracts: implementation plan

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

- `python -X utf8 -m unittest discover -s .trellis/scripts/tests -p test_cli_adapter.py`
- `Run the full Python suite as a diagnostic; the known obsolete marker failure stays open until T06. T01 requires zero adapter-test failures.`
- `Compare constructed arrays with recorded native help; do not execute a bypass.`

## Dependency Gate

T01 focused adapter acceptance precedes T06 marker repair. The final aggregate Python suite must pass after both; a known T06 failure is not a reason to change unrelated marker code in T01.

## Stop Conditions

Strong review owns permission semantics. Do not patch ignored generated adapters or change trust. No lowered threshold, deleted failure test, suppressed advisory or substituted evidence boundary counts as success.
