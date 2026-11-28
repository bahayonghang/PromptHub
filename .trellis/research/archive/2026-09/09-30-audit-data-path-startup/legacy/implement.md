# T05: Persisted data-directory startup resolution: implementation plan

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

- `cargo test --manifest-path src-tauri/Cargo.toml services::data_path::tests`
- `cargo test --manifest-path src-tauri/Cargo.toml commands::startup::tests`
- `cargo test --manifest-path src-tauri/Cargo.toml commands::window`
- `just fmt-check`
- `just clippy`
- `just test-rust`
- `T08 isolated native restart before native acceptance.`
- `Add WAL snapshot, in-flight/background writer drain, post-handoff mutation rejection, pointer failure and recovery regressions with synthetic databases.`
- `npx vitest run src/features/settings/settingsStore.test.ts`
- `just build`
- `just test`
- `just ci for this cross-boundary child.`

## Dependency Gate

Approve the minimal data-directory topology and read-only pending-restart behavior. Complete the handoff inventory/design review before task.py start; if that review expands scope, obtain a revised approval. Actual user path changes remain excluded.

## Stop Conditions

Do not operate on user data. Moving media or changing on-disk layout reopens scope review. Reuse existing fatal startup UI. No lowered threshold, deleted failure test, suppressed advisory or substituted evidence boundary counts as success.
