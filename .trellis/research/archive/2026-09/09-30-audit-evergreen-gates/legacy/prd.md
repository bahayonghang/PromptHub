# T07: Evergreen verification gates

## Goal

Evergreen verification gates. Parent requirements: R2, R5, R7. Priority: P2.

## Confirmed Finding

just ci omits Python harness tests, instruction checks, dependency audits and actionlint. CI runs on pull requests only.

## Scope

- `justfile`
- `.github/workflows/ci.yml`
- `.github/workflows/security-audit.yml (new)`
- `scripts/check-harness-contracts.py (new)`
- `.trellis/scripts/tests/test_harness_contracts.py (new)`
- `scripts/test-dashboard-timezones.mjs (new, if needed)`
- `docs/harness-workflows.md`
- `README.md`
- `README.en.md`

## Acceptance Criteria

- T07-AC1: A negative fixture proves the structural checker catches a broken import or missing documented rule path.
- T07-AC2: PR CI runs all existing gates plus Python, structural, and timezone regressions.
- T07-AC3: Independent npm/Cargo jobs expose findings and retain their receipts despite other failures.
- T07-AC4: Actionlint passes; receipts record command, revision, versions, exit code and evidence boundary.
- T07-AC5: Local/static success never substitutes for native, hosted or signed-update evidence.

## Authorization and Exclusions

Keep this task in planning. Approval of the final parent plan is required before task.py start. Preserve pre-existing changes. No commit, archive, push, release, live credentials, or production data operation is included.

No push, PR creation, hosted dispatch or app automation is authorized. No silent audit exceptions.
