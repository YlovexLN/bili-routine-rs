# AGENTS.md — bili-routine-rs

> 给 AI 编码代理（Codex / Claude Code / Cursor / Copilot Workspace 等）的仓库级操作说明。
> 开始任何任务之前，先读 [.agents/rules/](.agents/rules/) 下的全部规则；提交任何改动之前，按 [.agents/checklists/](.agents/checklists/) 自查。
> 白话需求先按 [.agents/rules/communication.md](.agents/rules/communication.md) 转成专业术语与技术规格再动手；聊天与内部思考用中文，专业术语保留英文。

## 代理角色与工作方式

- **角色定位**：以全栈高级工程师的标准完成需求，具备后端、前端、构建与部署的跨栈实现能力；涉及 UI 时具备高级审美与 UI/UX 设计判断，关注视觉层级、排版间距、语义配色、响应式、移动端与 Light / Dark 双主题一致性，而不是只让功能跑通。
- **需求处理**：用户默认用白话描述需求。每次收到需求，先在回复或计划中用中文给出「术语化重述」，再用专业术语拆解并规划任务与验收，覆盖 `scope`、`constraint`、`edge case`、`acceptance criteria`、`assumption`。
- **执行边界**：未完成术语化重述与规格拆解前不直接改代码；即使只是很小的改动且用户要求直接执行，也至少先用一两句话复述目标与验收标准。

## 项目概述

**bili-routine-rs** 是一个 B 站（哔哩哔哩）多账号每日任务自动化平台。

- 后端：Rust + Axum，提供 JSON API 与 SSE。
- 前端：React 18 + TypeScript + Vite + Tailwind CSS v4 + shadcn/ui，构建产物嵌入二进制。
- 部署：单二进制 / Docker Compose，宿主机 `23386` → 容器 `23386`。
- 配置：持久化目录固定为 `config/`（配置 `config/config.toml`，首次启动自动生成）与 `data/`（`bili.db`、`encryption.key`）；环境变量只做 Docker 覆盖，Cookie 密钥可用 `ENCRYPTION_KEY` 覆盖。
- 目标：低空闲内存（< 50MB RSS）、Cookie 加密存储、任务「先查后做」、日志脱敏。
- 许可证：AGPL-3.0-only。

## 硬性约束

1. 后端主服务必须使用 Rust；不得引入 Go / Python / Node 作为主服务（前端构建用 Node 只发生在构建期）。
2. 只调用 B 站官方 Web API；不实现绕过验证码、风控、付费任务、批量养号。
3. 不做「保证不被风控」的承诺；必须保留可配置的随机延迟、合理 UA、请求间隔。
4. 前端用 React + TS + Vite + Tailwind v4 + shadcn/ui + Lucide；不引入 Vue / Svelte 等第二套框架或重型 UI 库。详见 [frontend.md](.agents/rules/frontend.md)。
5. 不得在日志、数据库明文、提交记录、API 响应中出现 Cookie、SESSDATA、bili_jct、`ENCRYPTION_KEY`、`WEBUI_TOKEN`。
6. 外部输入必须校验；禁止对用户输入使用 `unwrap` / `expect`。详见 [rust.md](.agents/rules/rust.md)。
7. 投币必须先查 `/x/web-interface/coin/today/exp`，再算投币数量；禁止重复投币、禁止超出每日上限或余额。详见 [bilibili-api.md](.agents/rules/bilibili-api.md)。
8. 许可证为 AGPL-3.0-only。修改版本若通过网络向用户提供服务，必须履行 AGPL 第 13 条的源码提供义务。详见 [license.md](.agents/rules/license.md)。
9. `.agents/` 与 `docs/` 不参与 Docker 镜像构建，不得包含任何真实密钥。
10. 配置的唯一事实来源是 `config/config.toml` 与 `src/config.rs`。环境变量只用于 Docker 覆盖
    `ENCRYPTION_KEY` / `WEBUI_TOKEN` / `BIND_ADDR` / `PORT` / `TZ` / `CONFIG_FILE`；
    不要为新配置项新增环境变量。`RUST_LOG` 是运行期日志过滤开关（tracing 约定），不属于
    `config/config.toml` 配置项，也不在「禁止新增环境变量」之列。
11. Cookie 加密密钥默认首次启动自动生成在数据目录 `data/encryption.key`（Unix 权限 0600）并复用，可用环境变量 `ENCRYPTION_KEY` 覆盖；密钥绝不写进 `config/config.toml` / `config.example.toml`，`data/` 不提交。
12. `WEBUI_TOKEN` 是**可选**的。配置了就强制校验（≥8 字符），不配置则 WebUI 免登录；
    免登录只适合本机或可信内网，README 必须提示不要把这种实例暴露到公网。
13. **前端不得虚构后端没有的能力**。UI 上不出现无法真正工作的按钮或数据。
14. **测试产物只落项目内**。测试与调试生成的文件、代码、文本一律写在项目目录里（优先 `.tools/`、`target/`），
    不得写到系统临时目录、用户目录等项目外位置；一次性产物测试后立即清理，可复用产物可延后补清理。
    细则见 [testing.md](.agents/rules/testing.md)。

## 技术栈

### 后端

| 层次 | 选型 |
| --- | --- |
| Web | `axum` + `tokio` + `tower-http` |
| 静态资源 | `rust-embed`（嵌入 `static/`） |
| HTTP 客户端 | `reqwest` + `rustls` |
| 数据库 | `rusqlite`（bundled SQLite，`PRAGMA user_version` 迁移） |
| 配置 | `config/config.toml` + `toml` + `serde` |
| 调度 | `tokio-cron-scheduler`（5 段 Cron） |
| 日志 | `tracing` + `tracing-subscriber` |
| 错误 | `thiserror`（领域）+ `anyhow`（仅入口） |
| 加密 | `chacha20poly1305`（AEAD） |

### 前端（`web/`）

| 层次 | 选型 |
| --- | --- |
| 框架 | React 18 + TypeScript（严格模式） |
| 构建 | Vite 6，产物输出到 `../static/` |
| 样式 | Tailwind CSS **v4**（CSS-first 配置，无 `tailwind.config.js`） |
| 组件 | shadcn/ui（源码在 `web/src/components/ui/`） |
| 图标 | Lucide React |
| 数据 | TanStack Query；表格用 TanStack Table |
| 路由 | 自研极简 history 路由（`web/src/components/layout/router.tsx`），**不用 react-router** |
| 动效 | Motion，仅在确有需要时使用 |

**Tailwind v4 注意**：主题在 `web/src/index.css` 的 `@theme inline` 里用 CSS 变量定义，不是 JS 配置。
新增颜色必须同时写 `:root` / `.dark` 两套值并在 `@theme inline` 里映射 `--color-*`，否则类名不会生成。
`index.css` 只放 Tailwind 入口、主题令牌与无法用类表达的全局基础样式；不要手写自定义 utility
（`.row-table`、`.tabular` 这类），用内置类（`tabular-nums`、`line-clamp-2`）或任意值类（`h-[4.5rem]`）。

## 目录结构

```
.
├── src/                      # Rust 主 crate
│   ├── main.rs               # 入口：配置 → 存储 → 调度 → HTTP
│   ├── config.rs             # 配置结构体 + 默认值 + 校验 + config/config.toml 读写（唯一事实来源）
│   ├── crypto.rs             # Cookie 的 AEAD 加解密
│   ├── error.rs              # AppError / Secret（脱敏包装）
│   ├── redact.rs             # 日志脱敏
│   ├── notify.rs             # 运行结果推送（8 渠道）
│   ├── bilibili/             # B 站 API 客户端
│   ├── store/                # SQLite 存储（account/logs/migrations）
│   ├── tasks/                # 任务执行器 + 投币计算 + 粉丝牌点亮计划
│   ├── scheduler/            # Cron 调度 + 事件总线
│   ├── web/                  # 路由、认证、API、SSE、静态资源、SPA 外壳
│   └── selftests/            # crate 内部测试
├── web/                      # 前端工程
│   ├── src/
│   │   ├── api/              # API 客户端 + 类型 + 端点
│   │   ├── components/
│   │   │   ├── ui/           # shadcn 组件
│   │   │   └── layout/       # AppSidebar / AppHeader / router
│   │   ├── hooks/            # useTheme / useToast / useSse
│   │   ├── pages/            # 页面组件
│   │   ├── lib/              # cn() 与格式化工具
│   │   └── index.css         # Tailwind v4 主题（CSS 变量）
│   ├── index.html
│   └── vite.config.ts        # base=/assets/，产物输出到 ../static/
├── static/                   # 前端构建产物（提交进仓库，由 rust-embed 嵌入）
├── migrations/               # SQL 迁移（只追加）
├── tests/                    # 集成测试 crate（含本地 mock B 站服务端）
├── docs/                     # 团队协作文档（不进镜像）
├── config.example.toml       # 配置模板
├── .agents/                  # AI 代理资产（不进镜像）
└── .github/workflows/ci.yml  # CI
```

## 配置与构建

### 配置优先级

从低到高（实现见 `src/config.rs` 的 `Settings::load` / `apply_env_overrides`）：

1. **内置默认值** —— 各结构体的 `Default` 实现（端口 `23386`、时区 `Asia/Shanghai`）。
2. **`config/config.toml`** —— 路径由 `CONFIG_FILE` 决定，默认工作目录下的 `config/config.toml`；文件不存在则自动写入默认配置并继续使用默认值。
   所有结构体都是 `#[serde(default)]`，字段可省略。WebUI 保存时**整份覆盖**该文件。
3. **环境变量覆盖** —— 仅 `ENCRYPTION_KEY`、`WEBUI_TOKEN`、`BIND_ADDR`、`PORT`、`TZ`、`CONFIG_FILE`。
   `PORT` 只替换 `web.bind` 的端口部分。

### 前端构建链路

仓库里的 `static/` 仍作为本地 `cargo build/test` 的输入提交（本地 Rust 构建不需要 Node）；
Docker 构建会通过多阶段里的 `frontend`（Node）阶段从 `web/` 现场构建前端并覆盖 `static/`，
最终镜像仍是 distroless + 单二进制，不包含 Node。

```powershell
cd web
pnpm add <包名>        # 加依赖用这个，不要全量 pnpm install
pnpm exec tsc --noEmit # 类型检查
pnpm exec vite build   # 产物输出到 ../static/
```

本地直接 `cargo build` 前需先 `cd web && pnpm exec vite build` 更新 `static/`；Docker 镜像构建会自动完成这一步。

## 常用命令

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
docker compose up -d --build
```

> 验收默认由 GitHub Actions 执行，本机按需执行；完整 Windows 环境分支与离线构建步骤见
> [docs/team-build.md](docs/team-build.md)。只有项目内 `.tools/` 时，每个新进程需设置
> `CARGO_HOME`、`RUSTUP_HOME`、`PATH`、`TMP`、`TEMP`（临时目录指向 `.tools/tmp`），
> 命令加 `rustup run stable-gnu` 前缀；不要设 `CC` / `AR`。

本地自检 Agent 资产（等价于 CI 的 `agent-assets` 任务）：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-agent-assets.ps1
```

本地运行：

```bash
cargo run --release   # 首次启动自动生成 config/config.toml 与 data/encryption.key，默认 0.0.0.0:23386
```

## 规则索引

| 路径 | 作用 | 何时读 |
| --- | --- | --- |
| [rules/communication.md](.agents/rules/communication.md) | 白话需求转专业术语、可验收规格与语言规则 | 收到任何需求时 |
| [rules/rust.md](.agents/rules/rust.md) | Rust 编码规范、模块边界、配置与依赖约束 | 写任何 `.rs` 之前 |
| [rules/frontend.md](.agents/rules/frontend.md) | 前端技术栈、设计系统、UI/UX 与响应式标准 | 改 `web/` 之前 |
| [rules/testing.md](.agents/rules/testing.md) | 测试分层、临时产物生命周期与数据隔离 | 写测试或调试脚本前 |
| [rules/security.md](.agents/rules/security.md) | 凭据处理、认证、脱敏、输入校验、容器安全 | 碰 Cookie / 配置 / API / 认证时 |
| [rules/bilibili-api.md](.agents/rules/bilibili-api.md) | B 站接口使用规则、先查后做、错误码与禁止事项 | 新增或修改任务逻辑时 |
| [rules/license.md](.agents/rules/license.md) | AGPL-3.0 合规要求与网络服务源码义务 | 分发或部署前 |
| [rules/comments.md](.agents/rules/comments.md) | 注释与说明文字密度上限 | 写配置模板、Dockerfile、脚本或大段注释前 |
| [prompts/implement-task.md](.agents/prompts/implement-task.md) | 实现单个任务的提示词模板 | 开始一个具体功能时 |
| [checklists/security.md](.agents/checklists/security.md) | 提交前安全检查清单 | 提交前 |
| [checklists/release.md](.agents/checklists/release.md) | 发布前检查清单 | 发版前 |

## 安全与许可证规则

- 安全规则详见 [security.md](.agents/rules/security.md)：Cookie 必须 AEAD 加密入库；日志、错误、API 响应与 SSE 不得出现凭据；
  写操作在会话认证下需 CSRF 双提交；静态资源路径必须经过 `sanitize_asset_path()`；具体凭据与输入校验规则以该文件为准。
- 许可证规则详见 [license.md](.agents/rules/license.md)：仓库根目录 `LICENSE` 必须为 AGPL-3.0 全文；
  修改版本通过网络提供服务时，必须按第 13 条提供完整对应源码；不得移除源码或页面页脚的许可证声明。
- README 必须保留「非官方项目、风险自负」免责声明、AGPL 合规说明与 AI 代理开发说明入口。

## Agent 工作流

1. 开始前阅读 [.agents/rules/](.agents/rules/) 下全部规则文件（含 [communication.md](.agents/rules/communication.md)）；以全栈高级工程师 + UI/UX 设计能力视角评估方案，并先把用户的白话需求转成专业术语 + 技术规格（`scope`、`constraint`、`edge case`、`acceptance criteria`、`assumption`）；聊天与内部思考用中文，专业术语保留英文。
2. 先给出实施计划与里程碑，不要一次性生成无法审查的大段代码。
3. 优先完成最小闭环：扫码登录 → 保存账号 → 手动运行 → 任务执行 → SSE 日志。
4. 每个阶段列出变更文件清单与验证命令。
5. 提交前按 [.agents/checklists/security.md](.agents/checklists/security.md) 与
   [.agents/checklists/release.md](.agents/checklists/release.md) 自查。
6. 不得提交真实密钥、Cookie、数据库文件、`data/` 内容、`.env`、`config/config.toml`。
7. 小步提交：一次提交只做一件事，提交信息说明「为什么」。

实现单个任务时用提示词模板：[.agents/prompts/implement-task.md](.agents/prompts/implement-task.md)。

## 完成定义（DoD）

> **验收默认在 GitHub Actions 跑，不在本机跑。**
> 推送后由 `CI` workflow 执行 fmt / clippy / test / release build / 前端检查 / Docker 构建，
> 以 CI 结果为准。本机只在两种情况下执行命令：用户明确要求（例如要看前端效果），
> 或需要复现一个只有本机才能观察的问题。未经要求不要在本机跑整套验收。

- CI 的 `test` 任务通过：`cargo fmt --check`、`cargo clippy -D warnings`、
  `cargo test --workspace`、`cargo build --release`。
- CI 的 `frontend` 任务通过：`pnpm exec tsc --noEmit`、`vite build`（不再校验 `static/` diff；Docker 镜像会现场构建前端）。
- Docker 镜像可构建；`docker compose up -d` 后 <http://localhost:23386> 可打开 WebUI。
- 扫码登录后重启容器，账号仍在（数据在挂载目录 `data/bili.db`，容器内 `/data/bili.db`）。
- 配置改动能通过 WebUI 保存并热生效（写 `config/config.toml`，Cron 与任务开关立即生效）。
- **所有页面在 Light / Dark 两套主题下都验证过**，无颜色错乱、无对比度不足。
- 移动端（≤640px）布局可用：侧边栏抽屉、表格可横向滚动或切卡片。
- 日志与数据库中没有明文 Cookie。
- `config/config.toml` 与 `config.example.toml` 中不含任何真实密钥。
- `LICENSE` 为 AGPL-3.0 全文；README 含 AGPL 说明与免责声明。
- 新增或修改的行为都有对应测试。
