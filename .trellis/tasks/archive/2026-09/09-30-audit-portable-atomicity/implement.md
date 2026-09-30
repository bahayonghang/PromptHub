# T04: Portable import error atomicity: implementation plan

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

- `cargo test --manifest-path src-tauri/Cargo.toml services::portable::tests`
- `Add deterministic collision, partial-install, commit-failure and cleanup-failure regressions.`
- `just fmt-check`
- `just clippy`
- `just test-rust`
- `T08 owns isolated native export/preview/import success and failure smoke from the existing portable spec; service tests do not close that gate.`

## Dependency Gate

Independent source repair after approval; final combined gate is T07.

## Stop Conditions

Strong design/review owns transaction and filesystem ordering. No real backup/media operations or schema changes. No lowered threshold, deleted failure test, suppressed advisory or substituted evidence boundary counts as success.
