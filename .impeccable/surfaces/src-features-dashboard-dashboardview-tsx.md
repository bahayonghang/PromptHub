---
version: 1
slug: "src-features-dashboard-dashboardview-tsx"
primary_target: "src/features/dashboard/DashboardView.tsx"
related_targets: []
---

# Surface Brief — Dashboard

- Scope: 新增顶层视图 `src/features/dashboard/DashboardView.tsx`（Operate 模式）。
- Audience/job: 个人开发者回答三个问题——库里有什么（分布）、什么在用（排行）、最近活不活跃（趋势）。
- Constraints: 反 SaaS dashboard（无大卡片/渐变/阴影/装饰指标）；不引图表库，手绘 SVG/CSS；7 语言 i18n；WCAG 2.2 AA 键盘可达；仅 lucide 图标。
- Memorable moment: 主榜行内量条 + 等宽刻度读数的「仪器感」。
- Unresolved: 使用趋势冷启动（事件表为空）的兜底文案在实现时定稿。

## Direction contract

THESIS: 使用榜即主表格——第一眼回答「哪些 prompt 真正在被用」；拒绝 SaaS 大卡片指标墙，统计以工作台读数形态呈现。
OWN-WORLD: Mocha 深色面板、hairline 分隔、IBM Plex Mono 刻度读数、行内 CSS 量条；signal-blue 只给活跃/选中态，无渐变无阴影。
STORY: 指标条说规模，主榜说谁值得继续打磨，右侧三维分布说库的构成，底条趋势说最近活不活跃。
FIRST VIEWPORT: 顶部 38px 紧凑指标条（总数/收藏/版本/累计使用，mono 数字）；左 2/3 使用 Top 榜表格（行内量条 + 7 天 sparkline）；右 1/3 纵列类型三段条、文件夹 Top、标签 Top；底部 30 天趋势迷你柱图。
FORM: leaderboard-desk，用户从三结构（6/4/5）中锁定，seed 67d84325，code-led。
FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance.
