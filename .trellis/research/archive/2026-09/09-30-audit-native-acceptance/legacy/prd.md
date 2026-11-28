# T08: Supported bootstrap and native acceptance

## Goal

Supported bootstrap and native acceptance. Parent requirements: R2, R4, R6, R7. Priority: P2.

## Confirmed Finding

PATH Codex launcher fails while explicit desktop-bundled Codex 0.159.2 works. PATH Trellis0.6.17 is older than project beta.4. Supported toolchains and fresh sessions remain unverified.

## Scope

- `docs/harness-workflows.md`
- `.trellis/tasks/archive/2026-09/09-30-audit-native-acceptance/research/ (evidence)`

## Acceptance Criteria

- T08-AC1: Node22/Rust1.88 run the full gate, with environment failures reported separately.
- T08-AC2: The selected Codex executable starts and the isolated Trellis CLI/project reconstruction pair is compatible.
- T08-AC3: Five fresh-session receipts record native context, model and permission behavior; missing results remain UNVERIFIED.
- T08-AC4: Isolated native export/preview/import success and failure, and repeated directory restart scenarios, preserve expected synthetic data. The exact profile and command plan requires separate approval.
- T08-AC5: No production paths, credentials, signing, release or publication is used.

## Authorization and Exclusions

Keep this task in planning. Approval of the final parent plan is required before task.py start. Preserve pre-existing changes. No commit, archive, push, release, live credentials, or production data operation is included.

Audit approval does not authorize global reinstall or real data migration. Keep blocked interactive/environment acceptance open.
