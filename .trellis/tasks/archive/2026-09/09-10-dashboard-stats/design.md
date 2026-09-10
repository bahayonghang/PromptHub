# Dashboard 统计分析界面 — 技术设计

## 架构与边界

新增跨层切片，严格走既有三层：

```
DashboardView (src/features/dashboard/)
  → dashboardStore (zustand)
  → DashboardApi (src/features/dashboard/api.ts, 走 RuntimeBridge)
  → invoke("dashboard.stats")
  → commands/dashboard.rs (薄 adapter)
  → services/dashboard.rs (纯业务, 注入 &Connection, 不依赖 Tauri)
  → SQLite (prompts / prompt_versions / prompt_usage_events)
```

- 前端只在 `src/runtime` 内接触 `@tauri-apps/api`；Dashboard 通过 `bridge.invoke` 取数。
- 无数据变更事件总线：Dashboard 在视图激活（`activeView` 变为 `dashboard`）时重新拉取，沿用 `promptStore.refreshCounts` 的显式刷新模式（`src/features/prompts/promptStore.ts:319-333`）。

## 数据流与契约

### 1. Schema v8（`src-tauri/src/storage/mod.rs`）

- `CURRENT_SCHEMA_VERSION: 7 → 8`（`:51`），`MIGRATIONS`（`:58-409`）追加 version 8；`SCHEMA_SQL`（`:600-849`）同步加入新表（新装路径）。
- 新表 `prompt_usage_events`：
  ```sql
  CREATE TABLE prompt_usage_events (
    id TEXT PRIMARY KEY,
    prompt_id TEXT NOT NULL REFERENCES prompts(id) ON DELETE CASCADE,
    used_at INTEGER NOT NULL  -- epoch ms, 与 prompts.created_at 同基准
  );
  CREATE INDEX idx_usage_events_used_at ON prompt_usage_events(used_at);
  CREATE INDEX idx_usage_events_prompt ON prompt_usage_events(prompt_id, used_at);
  ```
- 规则：迁移是有意评审的变更，必须加升级测试（`src-tauri/AGENTS.md` Data 节）。
- 决策：prompt 删除时事件级联删除（本地优先、删除是显式行为，趋势随之收缩可接受）；历史 `usage_count` 不回溯进事件表（D2），趋势自本版本起累计。

### 2. `increment_usage` 写事件（`src-tauri/src/services/prompt.rs:1295-1309`）

- 现状是单条 `UPDATE ... RETURNING`。改为事务内两步：`UPDATE usage_count + 1` → `INSERT INTO prompt_usage_events`。
- 事务写法参照 `services/prompt.rs` 内既有多步写（如 `delete` / `duplicate`）；保持「不触碰 `updated_at`」语义（`:1291` 注释）与 `NOT_FOUND` 错误行为不变。

### 3. Dashboard 聚合服务（新增 `src-tauri/src/services/dashboard.rs`）

`stats(&Connection) -> Result<DashboardStats, AppError>`，单次调用返回视图所需全部数据（视图无分页需求，库为个人量级）：

```rust
// src-tauri/src/models/dashboard.rs, serde camelCase, 风格对齐 models/prompt.rs:227-235
DashboardStats {
  totals: { prompts, favorites, versions, totalUsage },   // versions = COUNT(prompt_versions), totalUsage = SUM(usage_count)
  typeDistribution: Vec<{ promptType, count }>,           // GROUP BY prompt_type
  folderDistribution: Vec<{ folderId, name, count }>,     // JOIN folders, 按 count 降序, Top 8 + 其余聚合为 other
  tagDistribution: Vec<{ tag, count }>,                   // json_each(tags), Top 8 + other
  usageTop: Vec<{ promptId, title, promptType, usageCount }>,  // ORDER BY usage_count DESC LIMIT 10
  usageTrend: Vec<{ day, count }>,                        // 近 30 天, 由 prompt_usage_events 按日聚合, 无事件的日补 0
  recentEdits: Vec<{ promptId, title, editedAt, sourceAction }>, // prompt_versions 最新 8 条
}
```

- 标签聚合复用 `tag_rows` 的容错解析模式（`services/prompt.rs:1316-1332` 附近）：单条坏 JSON 不破坏整体聚合。
- 时间基准：内部 epoch ms；`day` 用本地日期 `YYYY-MM-DD` 输出，与既有 wire ISO 惯例的取舍在此说明：趋势桶是日粒度标签而非时刻，字符串日期最简且无歧义。

### 4. 命令 adapter（新增 `src-tauri/src/commands/dashboard.rs`）

```rust
#[tauri::command(rename = "dashboard.stats")]
pub fn dashboard_stats(state: tauri::State<'_, AppState>) -> CommandResult<DashboardStats> {
    into_command(conn(&state).and_then(|conn| dashboard::stats(&conn)))
}
```

- 注册进 `lib.rs` 的 `invoke_handler!`（`:152-280`）。三件套缺一不可（service + adapter + 注册）。
- 错误走 `AppError` / `ErrorCode` 既有分类（`error.rs:22-53`）。

### 5. 前端（新增 `src/features/dashboard/`）

- `types.ts`：`DashboardStats` TS 镜像（camelCase 对齐 wire）。
- `api.ts`：`interface DashboardApi` + `createDashboardApi(bridge = runtime)` + 单例；`getStats(): Promise<DashboardStats>` → `"dashboard.stats"`。模式对齐 `src/features/prompts/api.ts:31-134`。
- `dashboardStore.ts`：zustand v5，`stats / loading / error / fetchStats()`，模式对齐 `promptStore`。
- `DashboardView.tsx` + 子组件（全部手绘，无图表库）：
  - `StatStrip`：顶部紧凑指标条（总数/收藏/版本/累计使用），等宽数字。
  - `UsageLeaderboard`：主表格，每行行内量条（复用/泛化 `src/components/ui/UsageBar.tsx` 的 CSS 量条先例）+ 标题 + 类型 chip。
  - `DistributionPanel`×3：类型三段条、文件夹水平条 Top 8、标签水平条 Top 8。
  - `TrendChart`：近 30 天迷你柱图（SVG，带基线与刻度值标注）。
  - 空态：0 prompt 时整视图空态（复用 `EmptyState` 组件）；趋势无事件时显示「自本版本起统计」提示条而非空图。
- 视图注册（四处 + 测试）：
  - `AppView`/`APP_VIEWS` 加 `"dashboard"`（`src/store/appStore.ts:9-12`）
  - `NAV_ENTRIES` 加主导航项（`src/components/layout/navigation.ts:22-25`，`labelKey` 如 `common.dashboard`）
  - `VIEW_COMPONENTS` 映射（`src/components/layout/AppShell.tsx:15-18`）；`src/components/views/` 加薄 re-export
  - 7 个 locale bundle（`src/locales/{en,zh,zh-TW,ja,fr,de,es}.json`）全部补 key
  - `src/components/layout/navigation.test.ts` 更新不变量与顺序断言

### 6. 视觉

沿用 DESIGN.md token（mocha-canvas/surface/elevated、signal-blue-dark、hairline divider）、`rounded.md/lg`、紧凑 padding；等宽数字用已有 `@fontsource/ibm-plex-mono`；禁止大卡片/渐变/阴影/玻璃（PRODUCT.md 反参考 + `docs/design/ui-modernization-plan.md:181`）。图标仅 lucide-react。

## 兼容与迁移

- 纯增量：新表 + 新命令 + 新视图，不改既有 wire 契约与表结构。
- v7→v8 升级路径与全新安装路径都要有测试；升级前启动安全备份是既有行为，不改动。
- 回滚：代码回退即可；残留的 v8 表无害（不被旧代码读取），`user_version` 不回退。

## 风险与权衡

- **趋势冷启动**：事件表零累计，趋势图前期近乎空白 → 用「总量指标条兜底 + 提示条」而非伪造历史。
- **删除即遗忘**：级联删除使趋势反映现存库而非历史全集——本地优先语义下可接受，写入 PRD 决策。
- **单发全量聚合**：个人库量级（百~千行）下 GROUP BY/json_each 成本可忽略；`idx_prompts_usage` 等索引已在（`storage/mod.rs:823-828`）。
