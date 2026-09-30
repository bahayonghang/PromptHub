# T08: Supported bootstrap and native acceptance: implementation plan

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

- `Approved explicit CLI version/help and isolated reconstruction commands.`
- `just ci with Node22/Rust1.88`
- `Five fresh-session harness smoke receipts`
- `Isolated Tauri restart/import scenarios`
- `git diff --check on owned docs/evidence`

## Dependency Gate

T08 has two approval boundaries. Offline/static environment command planning may proceed after parent approval. Install changes, fresh authenticated/model-invoking sessions and native app scenarios require a concrete separately approved execution plan, versions, synthetic profile paths and costs. Acceptance follows T01/T06 baseline docs and T04/T05 product repairs; T06 then appends evidence.

## Stop Conditions

Audit approval does not authorize global reinstall or real data migration. Keep blocked interactive/environment acceptance open. No lowered threshold, deleted failure test, suppressed advisory or substituted evidence boundary counts as success.
