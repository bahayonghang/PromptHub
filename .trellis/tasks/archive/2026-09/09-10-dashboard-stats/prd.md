# Dashboard 统计分析界面

## Goal

为 PromptHub 新增独立顶层 Dashboard 视图，集中展示 prompt 库的统计信息——分类分布（文件夹/标签/类型）、使用次数（排行 + 按时间趋势）——帮助用户了解库的构成与使用状况，识别值得继续打磨的 prompt。

## Background（代码调研确认的事实）

- 视图机制：无路由，`AppView = "prompts" | "settings"`（`src/store/appStore.ts:9-12`），经 `NAV_ENTRIES`（`src/components/layout/navigation.ts:22-25`）与 `VIEW_COMPONENTS`（`src/components/layout/AppShell.tsx:15-18`）注册；`navigation.ts:39-41` 有数量不变量校验，`navigation.test.ts:20-24` 固定 PRIMARY_NAV 顺序。
- 截图中的「资料库/收藏/最近/文件夹/标签」是 prompts 视图内的筛选栏（`src/features/prompts/components/PromptLibraryNav.tsx`），不是独立视图。
- 现有聚合命令仅 `prompt.counts`（`src-tauri/src/services/prompt.rs:741-803`）：总数、收藏数、按文件夹、按标签（`PromptCounts`，`src-tauri/src/models/prompt.rs:227-235`）。
- `prompts` 表有 `usage_count`、`created_at`、`updated_at`、`prompt_type`、`tags`(JSON)、`folder_id`、`is_favorite`，索引含 `idx_prompts_usage` 等（`src-tauri/src/storage/mod.rs:619-643, 823-828`）。
- 无使用历史：`usage_count` 只是计数器，`increment_usage` 不写时间戳（`services/prompt.rs:1291-1309`）；无事件表、无 `last_used_at`。
- 无「分类」实体概念；最近维度为 folders（树形）、tags（JSON 数组）、`prompt_type` + 自定义 `prompt_type_definitions`。
- `prompt_versions` 有每次修订的 `created_at` 与 `source_action`，可作编辑活动时间线。
- 前端无图表库；已有 CSS 量条 `UsageBar`（`src/components/ui/UsageBar.tsx`）为先例；等宽字体 `@fontsource/ibm-plex-mono` 已是依赖。
- 设计约束：`docs/design/ui-modernization-plan.md:181` 禁止 SaaS 式大卡片/装饰数据卡/玻璃模糊；PRODUCT.md 反参考同上。
- i18n：7 个语言包（en/zh/zh-TW/ja/fr/de/es），各 feature 有 i18nKeys 完整性测试。
- 无数据变更事件总线，store 变更后手动 `refreshCounts()`；Dashboard 沿用显式刷新。

## Key Decisions（用户已确认 2026-09-10）

- D1 分类维度：文件夹 + 标签 + prompt 类型三维并列。
- D2 使用统计：新增使用事件表（schema v8 迁移 + `increment_usage` 事务双写），支持按时间的真实使用趋势；历史 `usage_count` 不回溯，趋势自本版本起累计。
- D3 入口形态：独立顶层视图，侧栏主导航与 Prompts/设置平级。
- D4 结构方案：「使用榜主导的工作台」（leaderboard-desk）——指标条 + 左侧使用 Top 榜主表格 + 右侧三维分布纵列 + 底部 30 天趋势。经 impeccable concept-seed 三结构决策页锁定（seed 67d84325，code-led，direction contract 存于 `.impeccable/surfaces/src-features-dashboard-dashboardview-tsx.md`）。

## Requirements

- R1 新增 Dashboard 顶层视图：注册 `AppView`、导航入口、`VIEW_COMPONENTS`、7 语言 i18n key，并更新 `navigation.test.ts`。
- R2 分类统计：文件夹、标签、prompt 类型三个维度的数量分布。
- R3 使用统计：基于 `usage_count` 的 Top 排行；基于 `prompt_usage_events` 的近 30 天使用趋势。
- R4 后端：schema v8 新增 `prompt_usage_events`；`increment_usage` 事务内双写（不动 `updated_at`，保持 `NOT_FOUND` 语义）；新增 `dashboard.stats` 聚合命令（service 不依赖 Tauri，`CommandResult<T>` 信封，wire 名 `domain.action`，三件套齐全）。
- R5 视觉遵守既有设计体系：DESIGN.md token、hairline 分隔、等宽读数、行内 CSS 量条；无大卡片/渐变/阴影；手绘 SVG/CSS，不引图表库；图标仅 lucide-react。
- R6 数据获取走 Runtime Bridge；视图激活时显式刷新，沿用 `refreshCounts` 模式。
- R7 空态：0 prompt 时整视图空态；趋势无事件时提示「自本版本起统计」而非渲染空图。

## Acceptance Criteria

- [ ] 侧边栏出现 Dashboard 入口，点击切换到 Dashboard 视图，再切回 prompts 不丢失原筛选状态。
- [ ] Dashboard 展示文件夹/标签/类型三维分布与使用次数 Top 排行，数据与库内容一致。
- [ ] 触发一次 `prompt.incrementUsage` 后，`prompt_usage_events` 新增一行，Dashboard 趋势数据随之变化。
- [ ] schema v7→v8 迁移平滑：既有数据保留、`usage_count` 不变；新装与升级路径均有测试。
- [ ] 空库（0 条 prompt）时有得体空状态，不渲染破损图表。
- [ ] `just ci` 全门禁通过（含 `just build`、`just test`、`just fmt-check`、`just clippy`、`just test-rust`）；7 语言 i18n key 完整性测试通过。

## Out of Scope

- 不做使用率预测、不做跨设备/云端统计；历史使用次数不回溯进事件表。
- 不引入图表第三方库。
- 不改动 prompts 列表视图本身的功能。

## Technical Notes

- 技术设计（契约、迁移、数据流、风险）见 `design.md`；执行步骤与验证命令见 `implement.md`。
- sub-agent 上下文清单已配置：`implement.jsonl`（7 条）与 `check.jsonl`（4 条）。
