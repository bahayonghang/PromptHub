# PromptHub

简体中文 · [English](README.en.md)

PromptHub 是本地优先的 Rust 桌面应用。NSH 和 GPUI Fast 负责界面，SQLite 保存提示词和历史版本。桌面与独立 helper 直接调用同一套核心业务逻辑。

## 使用

- 用文件夹、标签和收藏整理提示词。列表和网格支持分页、排序和批量编辑，全文搜索使用 SQLite FTS5。
- 用 `{{variable}}` 填写模板变量，用 `@@标题` 引用其他提示词。复制后可以在元数据和仪表盘查看使用次数。
- 在历史记录中比较版本。恢复旧版本会新增一条修订，不会覆盖历史。
- 在 Playground 用已保存的版本运行 Local echo，或连接兼容 OpenAI 的服务。可以取消流式响应、比较多组用例并标记基线。
- 用主密码保护私密内容（scrypt 和 AES-256-GCM）。即使已解锁，私密提示词也不会出现在关键词结果或 helper 中。
- 预览和导入 `.prompthub` 包、导出 ZIP、管理备份或迁移数据库目录。WebDAV 和 S3 连接测试不会开启后台同步。
- 支持七种界面语言。托盘、快捷键、开机启动、通知及窗口效果取决于系统。普通构建不内置信任的更新源。

[PromptHub Skill](skills/prompthub/README.md) 通过配套的 helper 新建、检索、读取非私密提示词，或追加、替换、清空标签。桌面打开或隐藏到托盘时通过本机 IPC 操作，完全退出后由 helper 独占访问已初始化的库。

## 构建与启动

在仓库根目录使用 rustup、just 和 Python 3.12+（含 SQLite FTS5）。根目录的 `rust-toolchain.toml` 固定 Rust 1.100.1。Windows 需要 MSVC x64 和 Windows SDK。不要覆盖 `RUSTUP_TOOLCHAIN`。无需安装前端依赖。

| 命令 | 用途 |
| --- | --- |
| `just help` | 查看命令 |
| `just dev` | 编译并启动 Release，打开当前安装使用的库 |
| `just build` | 构建桌面与匹配的 helper，输出到 `target/release/` |
| `just install [OUTPUT]` | 省略路径时替换或安装本机 PromptHub 桌面与配套 helper（Windows 安装到已注册目录或 `%LOCALAPPDATA%\PromptHub`，macOS 安装到 `PromptHub.app`）；指定 `OUTPUT` 时仅导出到仓库外新目录的 `bin/`，不修改系统安装 |
| `just fmt` | 格式化整个工作区 |
| `just check` | 检查依赖图、仓库规则、格式和 Clippy |
| `just test` | 运行 core、helper、桌面及包验证器的 Rust 测试 |
| `just ci` | 执行静态检查、测试、时区与隔离进程回归、打包工具测试和 Release 构建 |

**`just dev` 会写入现有数据库，必要时会在安全备份成功后升级数据库。** 应用标识保持 `com.prompthub.desktop`。获得所有权后读取应用数据根目录的 `data/data-path.json`。仅当指针不存在时才选择默认的 `data/prompthub.db`。指针无效、数据库不存在、损坏或不可写时会报错，不会改用其他库或新建空库。已有实例会被激活；如需切换构建，请完全退出托盘进程。

首次使用时，直接运行 `target/release/prompthub-native`（Windows 加 `.exe`），不带参数。普通首次启动在没有指针且默认库缺失时可以初始化。自动化测试使用独立的绝对路径 `PROMPTHUB_TEST_APP_DATA_ROOT`；`just dev` 拒绝该变量，也不会使用测试安装目录。不要用开发命令做隔离验证。

## 目录与交付

- [native/](native/)：桌面、七种语言资源、更新验证和平台集成。
- [crates/core/](crates/core/)：业务操作、SQLite、加密、网络安全、单实例和 helper 协议。
- [crates/helper/](crates/helper/)：与桌面版本一致的本机 helper。
- [skills/prompthub/](skills/prompthub/)：Skill、启动器、用例和验收记录。

使用 `just package-windows OUTPUT`、`just package-macos OUTPUT` 或 `just package-linux OUTPUT RUNTIME` 生成平台包。请先阅读[工具和验收要求](native/README.md#platform-packages)。打包和 CI 通过不代表已完成安装、更新、签名或实机验收。[历史记录](docs/history/evidence/index.json)只适用于当时的构建。

目标为 main 或 dev 的拉取请求在 Windows 上运行 `just ci`，另行检查工作流。定期安全审计只检查根 Cargo.lock。另见[代码地图](code_map.md)、[开发工具约定](docs/harness-workflows.md)与[渲染器补丁许可](native/vendor/README.md)。

## 许可证

本项目重写自 [legeling/PromptHub](https://github.com/legeling/PromptHub)（AGPL-3.0）。如需发布，请遵循上游许可证条款。
