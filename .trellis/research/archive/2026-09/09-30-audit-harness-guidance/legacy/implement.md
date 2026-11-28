# T06: Durable five-harness guidance: implementation plan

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
- `Inspect emitted phase step 2.1 for claude/codex/grok/kimi/omp.`
- `Validate instruction links/imports and role/context paths.`
- `git diff --check on owned files`

## Dependency Gate

T01 settles argv. First publish baseline docs with explicit UNVERIFIED fields, then T08 produces later acceptance evidence, then the T06 owner appends evidence-only updates. There is no mutual prerequisite between T06 baseline work and T08 verification.

## Stop Conditions

Live parent permissions can override Codex role defaults. trellis-check self-fixes; review needs explicit read-only authority. No lowered threshold, deleted failure test, suppressed advisory or substituted evidence boundary counts as success.
