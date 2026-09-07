# Root design

## Architecture

Preserve the existing React -> Runtime Bridge -> Tauri command -> service -> SQLite boundary.
Keep network authorization policy in network_safety/AI/evaluation, crypto coordination in security/evaluation, UI drafts in the workbench, and task filtering in the existing workflow contract.
No new service platform, configuration mode, compatibility shim, schema, or dependency is needed.

## Evidence and failure ownership

research/audit.md is the one shared source for findings F1-F8, command outputs, harness sources, and evidence limits.
The children own implementation design and acceptance; the root owns integration, approval, and knowledge consistency.

| Priority | Finding | Child | Strong review focus | Lower-cost execution |
| --- | --- | --- | --- | --- |
| P1 | F1 | redirect-credential-boundary | Origin/auth propagation in both transports | Dummy request fixtures only |
| P1 | F2 | evaluation-rekey-consistency | Key/DB commit serialization and lock order | Paused-provider fixture only |
| P1 | F3 | harness-phase-context | Actual caller IDs and phase contents | Marker correction + focused tests |
| P1 | F4 | five-harness-guidance | Discovery, permissions, native vs local claims | Source-backed table and links |
| P2 | F5 | evaluation-input-drafts | Draft ownership and save semantics | Bounded UI/i18n patch and tests |
| P2 | F6 | matrix-cancel-terminal | Parent/child terminal consistency | Branch + deterministic tests |
| P2 | F7 | toolchain-ci-contract | Claimed floor and locked dependency graph | Docs/literal metadata synchronization |
| P2 | F8 | harness-adapter-arguments | Permission opt-in and exact session identity | Pure argument construction patch |

Strong review uses an available strong model in Codex or Claude Code; Grok can supply a separate read-only source opinion.
Kimi and OMP are viable explicit task-package executors after phase recovery. OMP can route providers by role; Kimi does not honor Claude model frontmatter.
No price ranking or runtime benchmark was conducted. A cheaper model must be selectable and cheaper in the actual account; the acceptance contract never weakens.

## Scheduling and exclusive ownership

1. Tooling lane: harness-phase-context -> harness-adapter-arguments -> five-harness-guidance -> toolchain-ci-contract.
2. Backend lane: redirect-credential-boundary -> evaluation-rekey-consistency -> matrix-cancel-terminal.
3. Frontend lane: evaluation-input-drafts, independent of backend/tooling.
4. Root integration and final knowledge reconciliation.

Backend children share evaluation.rs and prompt-evaluation-loop.md, so they are strictly serial.
The guidance child owns AGENTS.md, code_map.md, and docs/harness-workflows.md; toolchain child exclusively owns both READMEs and adds their guide links.
The frontend child owns state-management.md. Tooling test files are separate, but use one owner for common test setup if needed.
Every dispatched worker receives an explicit active task path, owned files, no-overlap constraints, and the same approval boundary.

## Approval and knowledge boundary

Planning artifacts are approved for creation now; every task remains planning.
Approval of this plan authorizes only selected local implementation and checks. No automatic push, global runtime install, real credential use, or external generator publication follows.
Accepted application contracts go to existing cross-layer/frontend specs; five-tool differences and local template drift go to docs/harness-workflows.md.
CLAUDE files remain sibling imports. The generated Kimi statement is corrected by a higher-authority version-scoped project note; upstream regeneration is a later explicitly targeted action.
Managed workflow edits can be overwritten by Trellis updates, so the guide must record the local delta and require rerunning its focused regression after regeneration.

## Risks and rollback

The rekey child must enforce one lock order and cannot hold a mutex across provider await.
The minimum-toolchain CI claim is pending until that exact toolchain executes the gate.
Fresh setup can prove file discovery without proving five native sessions, permissions, or trust. Keep those evidence levels distinct.
Rollback only selected child patches if acceptance fails; preserve unrelated work. No data migration/rollback tooling is needed.

