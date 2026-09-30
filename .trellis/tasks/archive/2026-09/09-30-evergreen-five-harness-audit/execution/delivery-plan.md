# Local delivery plan

Date: 2026-09-30. Authority: the user's approved repairs, T05 recommendation,
local commit/archive request, and registry-snapshot retention decision.

Use five work commits in dependency order, then one task-archive commit and one
journal commit. No push, PR, release, signing, or real-data operation is included.
The final file manifest is generated after independent review and the full gate.

| Commit | Exact source scope | Required evidence |
| --- | --- | --- |
| `fix(deps): 更新审计依赖并验证字体兼容性` | `package-lock.json`; `src-tauri/Cargo.toml`; `src-tauri/Cargo.lock`; `src-tauri/tests/fontdb_compatibility.rs`; `src-tauri/tests/fixtures/fonts/Tuffy.ttf`; `src-tauri/tests/fixtures/fonts/LICENSE.txt` | Supported complete gate; npm/Cargo audits; three fixture tests; upstream hashes/license; seven remaining warnings retained |
| `fix(dashboard): 按本地日历解析日期标签` | `src/features/dashboard/dates.ts`; `src/features/dashboard/dates.test.ts`; `.trellis/spec/cross-layer/dashboard-stats.md` | Three timezone suites and full frontend gate |
| `fix(portable): 回滚导入失败产生的媒体文件` | `src-tauri/src/services/portable.rs`; `.trellis/spec/cross-layer/prompt-library-foundations.md` | Portable rollback/fault fixtures and complete Rust gate |
| `fix(storage): 隔离数据目录切换并恢复启动选择` | `src-tauri/AGENTS.md`; `src-tauri/code_map.md`; changed `src-tauri/src/commands/{dashboard,data_path,evaluation,folder,media,mod,portable,prompt,prompt_type,rules,security,settings,startup,sync,version,window}.rs`; `src-tauri/src/lib.rs`; `src-tauri/src/services/{data_path,sync}.rs`; `src-tauri/src/state.rs`; `src/features/settings/settingsStore.test.ts`; `.trellis/spec/cross-layer/data-path-startup.md` | T05 clause review, deterministic handoff/rollback/startup tests, supported complete gate |
| `fix(harness): 对齐五套工具规则与验证门禁` | Task-only adapter patch; three `.trellis/scripts/tests/test_*.py` files changed by this task; root/frontend instructions; README pair; harness guide/spec/index; `justfile`; two gate scripts; CI/security workflow files; all nine task directories excluding ignored artifacts | Both committed beta.3 and local beta.4 harness suites; structural gate; actionlint; full supported gate; source-preservation checks |

## Isolation

The 20 pre-existing Trellis upgrade files listed in delivery-baseline.json stay
unstaged and byte-identical. The pre-existing `.trellis/reviews/` directory stays
untracked. `cli_adapter.py` is mixed: apply only the reviewed three-hunk patch to
the index; preserve unrelated DSH edits in the working tree.

The full npm registry snapshot and two copies of unrelated pre-existing source
remain local under exact ignore rules. Commit reduced evidence and hashes.
The licensed 172324-byte font fixture is intentionally included.

## Completion order

1. Settle owner writes, final independent review, and supported `just ci`.
2. Record exact counts, failures, residual warnings, and source fingerprints.
3. Compose messages with the git-commit skill helper; stage explicit paths or
   the reviewed adapter patch; create local `git commit -F` commits.
4. Archive eight children and parent with `task.py archive --no-commit`. Preserve
   native/hosted unverified boundaries and parent/child provenance. Repair live
   document and JSONL references, validate contexts and instruction links, then
   commit only the named archive paths and link repairs.
5. Record the work-commit hashes through `add_session.py --no-commit` and commit
   only the new journal changes. Verify final history, index, and preserved work.

Task archival is administrative closure of the authorized local work. T08-B/C,
hosted CI, real provider calls, native restart and signed updater acceptance
remain unverified. No PASS is inferred from archival.
