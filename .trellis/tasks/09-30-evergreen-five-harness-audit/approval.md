# Implementation approval

Date: 2026-09-30 (America/Chicago). User message: "批准实施".

The user approved the final staged plan from the audit turn. T01-T04 and T06-T07 implementation may proceed within their reviewed scope. T05 must close its write-path inventory and strong handoff design gate before task.py start; expanded scope requires a revised decision. T08 environment modifications and authenticated/native sessions require the exact additional execution plan described in the approved parent artifacts.

No commit, archive, push, release, signing, real credentials, real user-data operation, global skill modification, or Basic Memory write is authorized.

## T08-A additional approval

On 2026-09-30 the user explicitly approved: "批准 T08-A 隔离工具链与完整验收". The approved concrete plan is ../09-30-audit-native-acceptance/research/environment-execution-plan.md. Only isolated Node 22.23.3 / Rust 1.88.0 installation and npm ci / just ci are added. T08-B/C model/native sessions and T05 expanded scope remain unapproved.

## Additional repair and local delivery authorization

On 2026-09-30 the user requested "请尽可能修复然后提交改动和归档任务".
This authorizes further task repairs, local commits of task-owned changes and
task archival after verification. Preserve unrelated pre-existing work. Push,
PR, release, signing, production data and real credentials remain excluded.

The user then explicitly selected "批准推荐方案：保留全部迁移操作并保护路径指针".
This approves the T05 scope-amendment.md recommended design and its 12 additional
command files: operation admission/drain, stable pointer authority and
pointer-preserving promotion, with all existing migration actions retained.
The alternative migrate/overwrite prohibition is not selected. Synthetic local
tests and the supported full gate are authorized. T08-B/C authenticated/native
sessions still require their separate concrete execution plans.

## Bounded follow-up maintenance

Under the same further-repair request, source review selected fontdb 0.24.0
as a compatible maintenance migration. The exact scope is Cargo.toml,
Cargo.lock, tests/fontdb_compatibility.rs and the upstream Tuffy.ttf/license
fixture under src-tauri/tests/fixtures/fonts/. The used interfaces and Rust 1.88
contract remain unchanged. The new release owns a minimal subset derived from
ttf-parser 0.25.1; removing its package warning does not prove a parser security
fix. Source/fixture compatibility tests and the full gate remain mandatory.

The user selected local retention for the 2,269,297-byte npm-vitest.json registry
snapshot. Its exact local ignore rule, SHA256 and reduced tracked evidence are
recorded under T03 execution/registry/. No unrelated pre-existing Trellis upgrade
or review directory is included in the local delivery scope.
