# Dashboard 统计分析界面 — 执行计划

## 有序检查单

### 后端

1. [ ] Schema v8：`storage/mod.rs` 加 `prompt_usage_events` 至 `SCHEMA_SQL` 与 `MIGRATIONS`（version 8），`CURRENT_SCHEMA_VERSION`  bump 到 8；新增 v7→v8 升级测试。
2. [ ] `increment_usage` 改事务双写（usage_count + 事件行），保持 `updated_at` 不动与 `NOT_FOUND` 语义；补单元测试（事件行落库、计数仍 +1）。
3. [ ] `models/dashboard.rs` + `services/dashboard.rs`：`stats()` 聚合七段数据；单元测试覆盖空库、单 prompt、多标签、无事件趋势（补零）。
4. [ ] `commands/dashboard.rs` adapter + `lib.rs` `invoke_handler!` 注册 `dashboard.stats`。
5. [ ] 后端门禁：`just fmt-check` → `just clippy` → `just test-rust`。
   - 回滚点 A：至此为纯后端增量，可独立提交/回退。

### 前端

6. [ ] `src/features/dashboard/types.ts` + `api.ts` + `api.test.ts`（断言 wire name `"dashboard.stats"`，参照 `src/features/prompts/api.test.ts:68`）。
7. [ ] `dashboardStore.ts` + store 测试（fake API 注入，参照 `promptStore.test.ts` 的 `resetStore(makeApi({...}))` 模式）。
8. [ ] 组件与 `DashboardView.tsx`：StatStrip / UsageLeaderboard（行内量条）/ DistributionPanel×3 / TrendChart / 空态与趋势冷启动提示；jsdom 渲染测试（`// @vitest-environment jsdom` + `ensureBundle("en")`，参照 `PromptLibraryNav.test.tsx:25-60`）。
9. [ ] 注册四件套：`appStore.ts`、`navigation.ts`、`AppShell.tsx`、`components/views/` re-export；更新 `navigation.test.ts`；7 个 locale 补 key + 各 bundle i18n 完整。
10. [ ] 前端门禁：`just build` → `just test`。
    - 回滚点 B：前端整体可回退，后端契约不受影响。

### 收尾

11. [ ] 跨层总门禁：`just ci`。
12. [ ] impeccable finish：批量截图审查（应用内 Dashboard 实渲染），对照 Direction contract 修一轮；surface brief 已含 contract。
13. [ ] Phase 3.3 spec 更新评估（schema 迁移模式、Dashboard 聚合契约若有新知识则写回 `.trellis/spec/`）→ 3.4 提交。

## 验证命令

- 单测迭代：`cargo test dashboard --manifest-path src-tauri/Cargo.toml`、`cargo test increment_usage --manifest-path src-tauri/Cargo.toml`、`npx vitest run src/features/dashboard`
- 门禁：`just fmt-check`、`just clippy`、`just test-rust`、`just build`、`just test`、最终 `just ci`

## 风险文件

- `src-tauri/src/storage/mod.rs`（迁移——评审级变更，测试必须先行）
- `src-tauri/src/services/prompt.rs:1295-1309`（写路径改动，保持既有语义）
- `src/components/layout/navigation.ts` / `navigation.test.ts`（不变量校验，遗漏即 panic/测试红）

## 实现前置检查

- 三件套是否齐全（service/adapter/invoke_handler 注册）
- 7 个 locale 是否全部补 key（i18n 完整性测试会抓）
- 视觉是否触碰反参考（大卡片/渐变/阴影 → 打回）
