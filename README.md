<div align="center">

# PromptHub

**本地优先的 AI Prompt 管理桌面应用**

基于 Tauri 2 + React 18 + Rust 重写

简体中文 · [English](./README.en.md)

![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?style=flat-square&logo=tauri&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-1.90+-000000?style=flat-square&logo=rust&logoColor=white)
![React](https://img.shields.io/badge/React-18-61DAFB?style=flat-square&logo=react&logoColor=black)
![TypeScript](https://img.shields.io/badge/TypeScript-5-3178C6?style=flat-square&logo=typescript&logoColor=white)
![SQLite](https://img.shields.io/badge/SQLite-FTS5-003B57?style=flat-square&logo=sqlite&logoColor=white)

![macOS](https://img.shields.io/badge/macOS-000000?style=flat-square&logo=apple&logoColor=white)
![Windows](https://img.shields.io/badge/Windows-0078D6?style=flat-square&logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-FCC624?style=flat-square&logo=linux&logoColor=black)

</div>

---

PromptHub 把你的 Prompt、Prompt 版本集中放进一个本地工作区，提供全文搜索、加密保护、AI 测试以及备份能力。

数据默认存在你自己的电脑上。

> **Tauri 2 + React remains the default desktop and recovery path on all platforms.**
> The Rust NSH/GPUI Fast host is an [opt-in candidate](#native-candidate).
> The original Electron app in `ref/PromptHub` is read-only.

## 目录

- [核心能力](#核心能力)
- [技术栈](#技术栈)
- [环境要求](#环境要求)
- [快速开始](#快速开始)
- [常用命令](#常用命令)
- [Native candidate](#native-candidate)
- [持续集成](#持续集成)
- [项目结构](#项目结构)
- [架构概览](#架构概览)
- [开发与 harness 指引](#开发与-harness-指引)
- [许可证](#许可证)

## 核心能力

### 📝 Prompt 管理
- Organize prompts in nested folders, apply tags and edit selections in batches.
- 模板变量 `{{variable}}`，复制 / 测试时填值
- 基于 SQLite FTS5 的全文搜索
- Link other prompts with `@@Title` and keep media references in the definition.
- 用 Codex 保存非私密提示词、查库、按 ID 读取，以及给单条记录追加、替换或清空标签。桌面完全退出或驻留托盘时都可用。[技能安装与使用](skills/prompthub/README.md)

### 🕒 版本控制
- Compare saved revisions or restore one as a new revision without losing earlier history.

### 🤖 AI 测试
- Run saved revisions with Local echo or an OpenAI-compatible endpoint.
- 流式响应，支持取消在途请求
- Compare revisions and profiles across test cases, review results and move baseline or candidate labels.

### 💾 数据、同步与备份
- 本地优先，数据默认留在本机
- Preview portable `.prompthub` imports, export bundles and manage local backups.
- ZIP 导出选定范围
- WebDAV and S3 connection tests do not schedule background sync.

### 🔐 隐私与安全
- 主密码保护，AES-256-GCM 加密（scrypt 派生密钥）
- Private prompts stay out of keyword results and the helper, even when unlocked.
- 跨平台离线运行：Windows / macOS / Linux

### 🌐 系统集成与多语言
- 全局快捷键、开机自启、系统通知、托盘
- Unmanaged builds have no trusted update source.
- 7 种界面语言：简体中文、繁體中文、English、日本語、Deutsch、Español、Français

## 技术栈

| 层 | 技术 |
| --- | --- |
| 桌面框架 | Tauri 2 |
| 后端 | Rust 2021（rusqlite + FTS5、r2d2 连接池、tokio、reqwest/rustls） |
| 前端 | React 18 + TypeScript 5 + Vite 6 |
| 状态管理 | Zustand |
| 样式 | TailwindCSS 3 + PostCSS |
| 国际化 | i18next + react-i18next |
| 图标 | lucide-react |
| 加密 | aes-gcm + scrypt + rand |
| 测试 | Vitest + fast-check（前端）、proptest（Rust） |

## 环境要求

These are build requirements for the default desktop. Installed users do not need Node.js, Rust or `just`. The optional Codex skill uses Python 3.8+ and the matching desktop helper.

- **Node.js** 24（`package.json` `engines` 与 CI 使用的支持版本）
- **Rust** ≥ 1.90（含 Cargo；当前锁定依赖图要求该下限）
- **Tauri 系统依赖**：请按官方文档安装对应平台的依赖（Windows 需 WebView2 与 MSVC 构建工具，macOS 需 Xcode Command Line Tools，Linux 需 webkit2gtk 等）。详见 [Tauri Prerequisites](https://tauri.app/start/prerequisites/)。

## 快速开始

```bash
# 克隆仓库
git clone https://github.com/bahayonghang/PromptHub.git
cd PromptHub

# 安装前端依赖
npm install

# 启动桌面端开发环境（Vite + Tauri 原生窗口）
npm run tauri dev
```

构建可分发的安装包：

```bash
npm run tauri build
```

构建产物会输出到 `target/release/bundle/`，按宿主操作系统生成对应安装包（Windows: nsis / msi，macOS: app / dmg，Linux: appimage / deb）。

## 常用命令

| 命令 | 用途 |
| --- | --- |
| `npm run dev` | 仅启动 Vite 前端开发服务器（http://localhost:5173） |
| `npm run tauri dev` | 启动完整桌面端开发环境 |
| `npm run build` | 前端类型检查 + Vite 生产构建 |
| `npm run tauri build` | 构建桌面端安装包 |
| `npm run preview` | 预览前端生产构建 |
| `npm run test` | 运行前端 Vitest 测试 |
| `just frontend-deps` | Install React dependencies. |
| `just legacy-fmt` / `just legacy-fmt-check` / `just legacy-clippy` | Format or lint the workspace that includes Tauri. |
| `just legacy-test-rust` | Build the standalone core and helper, then test the Tauri workspace. |
| `just skills-install` | 按 `skills-lock.json` 将项目技能安装到 `.agents/skills/` 与 `.claude/skills/`（可传参指定其他 agents） |
| `just test-harness` | Python adapter, phase-renderer and structural-checker regression tests |
| `just legacy-check-harness` / `just legacy-test-skill` | Check the full checkout and legacy sidecar pairing. |
| `just frontend-test-timezones` | Run React Dashboard date regressions in UTC, America/Chicago and Asia/Shanghai. |
| `just frontend-test` | Run the legacy React Vitest suite. |
| `just legacy-ci` | Run the React and Tauri gate, including harness and three-timezone checks. |

## Native candidate

Use a disposable account, synthetic data and Local echo. Copy changes the clipboard and System can change login registration. Quit fully, including the tray, before switching hosts. Both hosts share the Rust core and library ownership.

**Temporary library:** `just dev`, `just gpui-dev` and `just gdev` override `PROMPTHUB_TEST_APP_DATA_ROOT` with a different retained folder on every run. Keep the printed location private. The window identifies the temporary session even after you add prompts. An empty library on the next run does not mean your prompts were deleted. If a search finds nothing, clear the filters instead.

**Existing library:** `just dev-live` opens the library selected by Tauri, including a configured data directory. **This can write changes and upgrade the schema in place.** A required safety backup must succeed before an upgrade. Unset both `PROMPTHUB_TEST_APP_DATA_ROOT` and `PROMPTHUB_TEST_INSTALL_ROOT` first. The command rejects a test data root. It never creates a missing database, changes the pointer or imports data. Only ordinary installed first run can create a missing default library outside temporary development sessions.

Both commands build the matching Release helper. If another desktop owns the library, `just dev-live` activates it once. Quit the owner completely, including the tray, before switching. A failed activation does not start another writer. Check the selected location locally in Settings → Data directory. Never publish it or point a temporary profile at it.

To reopen a synthetic Windows library after **Quit**, use the same Release build and paired helper. From the repository root run `python -B -X utf8 -` with the following input, replacing the example with the exact absolute test directory printed by `just dev`. Never use an installed profile or a directory with a data-path redirect.

```python
import os, pathlib, subprocess, tempfile
root = pathlib.Path(r"C:\Temp\prompthub-native-example")
data = root / "data"
db = data / "prompthub.db"
if (not root.is_absolute() or root.parent != pathlib.Path(tempfile.gettempdir())
        or not root.name.startswith("prompthub-native-") or not db.is_file()
        or db.resolve(strict=True) != db or os.path.lexists(data / "data-path.json")):
    raise SystemExit("Expected a retained, unredirected test library")
subprocess.run(["native/target/release/prompthub-native.exe", "--dev-temporary"], check=True,
               env=dict(os.environ, PROMPTHUB_TEST_APP_DATA_ROOT=str(root)))
```

The library supports paged search, list and grid views, favorites and batch editing. Folders and tags scroll separately from the main navigation. Back restores your place in the library unless you changed views, lost access or the prompt disappeared.

Use List to scan titles, summaries and usage counts. Choose Updated, Created, Title or Uses to sort in either view. Choose the same heading again to reverse the direction. Toggle Batch beside the List and Grid icons to select multiple prompts. At larger text sizes, hover over a batch command for its name.

Use Grid to compare descriptions in up to four columns. Prompts without a description show their available type, update date and tags. Zooming or resizing the window changes how many cards fit across the pane. The count and actions stay at the bottom of each card.

Drag the divider to resize navigation in the library and Dashboard. Press Escape to cancel a drag. Tab to the divider and use Left or Right to adjust it. Home or a double-click restores the default width. The native desktop remembers the width locally across restarts. At 760 logical pixels or narrower, navigation switches to icons and restores your choice when space permits. Settings keeps its own fixed layout.

Dashboard separates lifetime totals from local-day activity. Use the command palette to find a prompt or switch views.

Click a row or card once to select it. Choose Edit, double-click its body or press Enter to open Content. Check usage, update time and revision in Metadata. Locked prompts offer read-only Info and keep Copy disabled until you unlock. In Batch, a click, a double-click or a single Enter press toggles membership once. Edit and Info stay disabled. Favorite and Copy leave membership unchanged.

Switch editor tabs with the arrow keys without losing the draft. History compares saved revisions and asks before restoring one. Playground runs a saved version, not your unsaved edits. Choose Local echo to try it without a network request or API key.

In Settings, press Ctrl+F to search all nine categories in the current language. Use the arrow keys and Enter to go to a control. Search looks at public labels and descriptions, not your values. If a setting is unavailable, the result explains what it needs without changing anything. Escape clears the search before returning to the library.

On active Windows 11 build 22621 or later, the top dialog or command palette can blur the workbench beneath it. Text fields and covered dialogs stay solid. Turning off transparency or advanced effects, enabling high contrast or leaving the window switches to a solid panel. Other platforms use solid panels. See the [Windows renderer patch and license](native/vendor/README.md).

The native desktop supports seven languages. System controls depend on your platform. There is no Rules workspace or separate media browser.

Run these developer commands from the repository root with rustup (native Rust 1.100.1, helper 1.90.0), `just` and Python. Leave `RUSTUP_TOOLCHAIN` and `CARGO_TARGET_DIR` unset so each workspace uses its own toolchain and build outputs. Use a new absolute `OUTPUT` directory outside the checkout for each build. `RUNTIME` is the pinned Linux Type 2 AppImage runtime.

| Command | Purpose |
| --- | --- |
| `just deps` | Fetch locked GPUI dependencies and check the helper graph. |
| `just fmt` / `just fmt-check` / `just clippy` | Format, check formatting or lint only the GPUI workspace. |
| `just test-rust` | Run GPUI Rust tests and package replay. |
| `just check-shared` | Check native instructions, the launcher, the shared core and helper. |
| `just check-harness` / `just test-skill` | Check native guidance or test the standalone launcher. |
| `just test` / `just native-test` | Run the GPUI desktop, migration and packaging tests. |
| `just ci` / `just native-ci` | Run the native and shared Rust checks, Dashboard timezones, tests and Release build without React or Tauri. |
| `just test-timezones` / `just native-timezones` | Check Rust Dashboard dates in UTC, America/Chicago and Asia/Shanghai. |
| `just native-check` | Check locked dependencies, lint, test and build the release desktop and helper. |
| `just native-standalone OUTPUT` | Export committed sources without the legacy build inputs. Run `just native-ci` in the new directory to test and build. |
| `just native-debug` | Build for debugging. |
| `just dev` / `just gpui-dev` / `just gdev` | Same as `just native-run`: launch GPUI Release with a fresh isolated library. The printed directory is retained after Quit. |
| `just dev-live` | Open the existing Tauri-selected library with write access. Schema upgrades require a safety backup. |
| `just build` / `just gpui-build` | Same as `just native-build`: build the GPUI Release desktop and helper without Node or Vite. The legacy frontend gate is `just frontend-build`. |
| `just install [OUTPUT]` / `just gpui-install [OUTPUT]` / `just ginstall [OUTPUT]` | Install both binaries under `OUTPUT/bin` or a new temporary prefix. No system registration or replacement. Set `PROMPTHUB_TEST_APP_DATA_ROOT` to a fresh absolute directory before running either binary manually. |
| `just native-windows OUTPUT` | Package Windows x64 NSIS and MSI candidates. |
| `just native-macos OUTPUT` | Package the universal macOS app and DMG. |
| `just native-linux OUTPUT RUNTIME` | Package Linux x86_64 deb and AppImage candidates. |

See [build requirements and retirement gates](migration/native/README.md#reversible-retirement-48). The [evidence index](migration/native/evidence/index.json) records development checks, not installed qualification. Keep Tauri until all targets have installed evidence and signed-off [archive and rollback checks](migration/native/README.md#archive-and-rollback). For recovery, restore only the verified same-format desktop and helper, select their matching launcher and leave the library in place.

## 持续集成

`.github/workflows/ci.yml` 仅在指向 `main` 或 `dev` 的 pull request 上运行。直接 push 不触发该工作流。

旧版作业安装 Node.js 24 与 Rust 1.90，然后执行 `npm ci` 与 `just legacy-ci`。
The separate [native Windows job](README.en.md#continuous-integration) uses
Rust 1.100.1 and an independent lockfile. Tauri remains the default.

PR verification also provisions Python and checks workflow syntax with actionlint.
`.github/workflows/security-audit.yml` runs independent npm and Cargo audit jobs
on a weekly schedule or manual dispatch. Each job retains its own receipt and
failure status. Audit findings are not suppressed by a product-test failure.
Run `npm audit --json` and `cargo audit --file Cargo.lock --json` locally
when dependencies change. Local/static passes do not prove hosted CI, native
WebView, fresh harness sessions, or signed updates. Supported toolchain versions
for the default desktop remain Node 24 and Rust 1.90. Audit the independent
native resolution with `cargo audit --file native/Cargo.lock --json`.

忽略的 live provider smoke 测试（`live_openai_compatible_smoke`）在未设置 `PROMPTHUB_LIVE_OPENAI_*` 时保持跳过。该作业不构建原生安装包，不驱动桌面 UI，不签署 updater 产物。`src-tauri/tauri.conf.json` 中的 updater `pubkey` 为占位符。

## 项目结构

```text
PromptHub/
├── AGENTS.md               # 应用规则（单一真源）
├── code_map.md             # 搜索与导航锚点
├── docs/
│   └── harness-workflows.md  # 五套 harness 发现、恢复与证据边界
├── .trellis/               # Trellis 工作流、规范与任务
├── .github/workflows/ci.yml
├── src/                    # React 前端
│   ├── components/         # 布局与视图组件
│   ├── features/           # 业务模块（prompts / settings / system）
│   ├── locales/            # 7 种语言的国际化资源
│   ├── runtime/            # React's Runtime Bridge to Tauri
│   ├── store/              # Zustand 状态
│   └── theme/              # 主题与设计 token
├── Cargo.toml              # Rust 1.90 workspace and release version
├── crates/
│   ├── core/               # Typed operations, services, storage, ownership and helper protocol
│   └── helper/             # Standalone desktop helper and process tests
├── native/                 # Opt-in NSH/GPUI Fast host and independent Cargo.lock
├── migration/native/       # Replay procedures, package builders and rollback index
├── src-tauri/              # Tauri desktop host
│   ├── src/                # Runtime Bridge commands, events, windows and updater
│   ├── Cargo.toml
│   └── tauri.conf.json
├── ref/PromptHub/          # 只读参考实现（原 Electron 版本）
└── .kiro/specs/            # 重写的需求 / 设计 / 任务规格文档
```

## 架构概览

- **Shared core**: the native candidate calls typed Rust operations directly. The default desktop adapts them to Tauri commands returning `CommandResult<T>` and sends asynchronous notifications through Tauri events.
- **运行时桥接层（Runtime Bridge）**：前端所有后端调用与事件订阅都经过 `src/runtime`，组件不直接依赖 `@tauri-apps/api`。桥接层还提供能力描述符（capability descriptor），对不可用能力的调用直接短路返回错误。
- **存储引擎（Storage Engine）**：Rust 原生持久化层，使用 bundled SQLite（含 FTS5）与 r2d2 连接池，时间戳统一以 UTC 毫秒 / ISO 8601 表示。

> 本次重写重新设计了存储层，不提供旧 Electron 数据迁移。桌面安装包配套的本地助手供 [PromptHub 技能](skills/prompthub/SKILL.md) 调用；通用 CLI 和 Web 产品仍在仓库范围之外。

## 开发与 harness 指引

- 应用规则：[AGENTS.md](./AGENTS.md)
- 搜索路由：[code_map.md](./code_map.md)
- Trellis 工作流：[.trellis/workflow.md](./.trellis/workflow.md)
- 五套 harness 的启动、忽略适配器重建与原生证据边界：[docs/harness-workflows.md](./docs/harness-workflows.md)

`.claude/`、`.codex/`、`.grok/`、`.kimi-code/`、`.omp/`、`.agents/` 为 gitignore 的生成本地适配器。按 `docs/harness-workflows.md` 重建。不要手改这些目录。

### 安装项目开发技能（Skills）

项目开发技能锁定在 `skills-lock.json` 中，仓库自带的 `skills/prompthub/` 会单独安装。克隆仓库或新建工作树后可用 `just skills-install` 还原到当前项目：

```bash
# 默认仅安装到 .agents/skills/ 和 .claude/skills/
just skills-install

# 指定其他一个或多个 agents（空格、逗号或 -a/--agent 均可）
just skills-install windsurf
just skills-install claude-code windsurf
just skills-install "claude-code grok"

# 仅安装到 .agents/skills/，或链接到全部支持的 agents
just skills-install universal
just skills-install "*"

# 透传额外选项（如 --dry-run、--force、--frozen-lockfile）
just skills-install --dry-run
just skills-install claude-code windsurf --force
```

## 许可证

本项目重写自 [legeling/PromptHub](https://github.com/legeling/PromptHub)（AGPL-3.0）。如需发布，请遵循上游许可证条款。
