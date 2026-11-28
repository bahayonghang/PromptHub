# T03: Dependency advisories and reachability: implementation plan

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

- `npm audit --json`
- `cargo audit --file src-tauri/Cargo.lock --json`
- `cargo tree --manifest-path src-tauri/Cargo.toml --locked -i <reviewed-package>`
- `just ci under Node 22 and Rust 1.88`
- `Review affected network_safety, evaluation, sync, notification and updater tests.`

## Dependency Gate

Exact supported-toolchain preparation is in T08. T07 integrates the security gate.

## Stop Conditions

Security reachability, upstream upgrades, exceptions, and MSRV changes require strong review. No lowered threshold, deleted failure test, suppressed advisory or substituted evidence boundary counts as success.
