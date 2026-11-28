# Design

## Boundary and mechanism

Use an explicit supported Node line (proposed Node 22) and a Rust floor of 1.88, which the current selected dependency metadata requires; verify that exact floor before declaring support. Add package engines matching the chosen supported line and synchronize only root package-lock metadata if tooling requires it; no dependency versions change. Have the existing Windows CI job select the stated Node/Rust toolchains and components with existing tooling, then npm ci and just ci. Local installed Node 26/Cargo 1.98 passing is not floor acceptance; if the baseline is not available locally, record the CI result as pending rather than installing a user-global toolchain. Preserve PR-only trigger policy. Update README tree/routing and link to docs/harness-workflows.md after that guide exists; leave the existing README language pairing intact.

## Owned files

- README.md
- README.en.md
- package.json
- package-lock.json (root engines metadata only, if needed)
- src-tauri/Cargo.toml
- src-tauri/AGENTS.md
- .github/workflows/ci.yml

## Scheduling

After five-harness-guidance. README ownership belongs only to this child. Final combined application gate may be reused if run after the last relevant edit.

## Harness and model allocation

Strong model reviews the baseline/lockfile and CI contract. A cheaper model can synchronize docs and literal metadata with strict version-diff review.
The harness is not a model ranking. Verify model availability and actual account price before calling a choice cheaper. No billable comparative trial is required.

## Durable writeback

- docs/harness-workflows.md is updated by the five-harness-guidance child with this child's accepted result.
Applicability: application invariants apply to all five tools; native adapter details apply only to the named tools. Project docs remain the source of truth. No user-global skill or team-vault update is included in this execution target.

## Rollback and limits

Revert only this child's patch before delivery if a required invariant fails. Preserve other children and all unrelated user data. No compatibility shim or database migration is introduced. Missing native/provider/CI evidence remains UNVERIFIED.

