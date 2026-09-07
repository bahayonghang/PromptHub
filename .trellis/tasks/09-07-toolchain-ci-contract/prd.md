# Align supported toolchain and CI evidence

## Goal

Build prerequisites, manifests, and CI must describe an actually supported toolchain rather than unsupported minimums.

## Confirmed evidence

Priority: P2. Source: README.md:96; README.en.md:96; src-tauri/Cargo.toml:7; src-tauri/AGENTS.md:8; package-lock.json:4346; .github/workflows/ci.yml:3.
See the root research/audit.md for evidence level and baseline results. Current task status remains planning.

## Requirements

- R1：Build prerequisites, manifests, and CI must describe an actually supported toolchain rather than unsupported minimums.
- R2：Preserve existing contracts outside this child and verify the correction with focused, meaningful checks.
- R3：Record the approved invariant and tool applicability in the owning project documentation after validation.

## Acceptance Criteria

- [ ] AC1（R1，R2）：Node and Rust prerequisites agree across both READMEs, package metadata, backend guidance, and CI; locked dependencies meet the chosen floor.
- [ ] AC2（R1，R2）：A clean CI job verifies the declared supported baseline using npm ci and the existing full gate, without a dependency upgrade or lockfile resolution change.
- [ ] AC3（R1，R2）：README points to the tracked five-harness guide and current Trellis/code-map locations; PR-only CI, skipped provider smoke, native package/UI and updater signing evidence are accurately bounded.
- [ ] AC4（R2）：All checks in implement.md pass, or unavailable external acceptance remains explicitly pending; no unsupported success claim.
- [ ] AC5（R3）：The owning project guide/spec records the accepted behavior and relevant tools after execution.

## Scope and authorization

This turn creates planning artifacts only. Implementation requires approval of the current root plan. No real credentials, schema changes, external writes, commits, global installation, or task activation.
Do not install absent local runtimes, add dependencies/actions, trigger/push CI, or publish a release under this plan. Hosted baseline execution needs the normal authorized PR/CI delivery route; until then the minimum-toolchain claim is explicitly UNVERIFIED.
