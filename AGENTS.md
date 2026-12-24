# AGENTS.md — bili-routine-rs

> 给 AI 编码代理（Codex / Claude Code / Cursor / Copilot Workspace 等）的仓库级操作说明。
> 开始任何任务之前，先读 [.agents/rules/](.agents/rules/) 下的全部规则；提交任何改动之前，按 [.agents/checklists/](.agents/checklists/) 自查。
> 白话需求先按 [.agents/rules/communication.md](.agents/rules/communication.md) 转成专业术语与技术规格再动手；聊天与内部思考用中文，专业术语保留英文。

## 项目概述

**bili-routine-rs** 是一个 B 站（哔哩哔哩）多账号每日任务自动化平台。

- 后端：Rust + Axum，提供 JSON API 与 SSE。
- 前端：React 18 + TypeScript + Vite + Tailwind CSS v4 + shadcn/ui，构建产物嵌入二进制。
- 部署：单二进制 / Docker Compose，宿主机 `23386` → 容器 `23386`。
- 配置：主配置是工作目录下的 `config.toml`（首次启动自动生成），环境变量只做 Docker 覆盖；Cookie 密钥自动生成在数据目录 `encryption.key`，也可用 `ENCRYPTION_KEY` 覆盖。
- 目标：低空闲内存（< 50MB RSS）、Cookie 加密存储、任务「先查后做」、日志脱敏。
- 许可证：AGPL-3.0-only。

## 硬性约束

1. 后端主服务必须使用 Rust；不得引入 Go / Python / Node 作为主服务（前端构建用 Node 只发生在构建期）。
2. 只调用 B 站官方 Web API；不实现绕过验证码、风控、付费任务、批量养号。
3. 不做「保证不被风控」的承诺；必须保留可配置的随机延迟、合理 UA、请求间隔。
4. **前端**用 React + TS + Vite + Tailwind v4 + shadcn/ui + Lucide。不引入 Vue/Svelte 等第二套框架，不引入重型 UI 库。
5. 不得在日志、数据库明文、提交记录、API 响应中出现 Cookie、SESSDATA、bili_jct、`ENCRYPTION_KEY`、`WEBUI_TOKEN`。
6. 外部输入必须校验；禁止对用户输入使用 `unwrap` / `expect`。
7. 投币必须先查 `/x/web-interface/coin/today/exp`，再算投币数量；禁止重复投币、禁止超出每日上限或余额。
8. 许可证为 AGPL-3.0-only。修改版本若通过网络向用户提供服务，必须履行 AGPL 第 13 条的源码提供义务。
9. `.agents/` 与 `docs/` 不参与 Docker 镜像构建，不得包含任何真实密钥。
10. 配置的唯一事实来源是 `config.toml` 与 `src/config.rs`。环境变量只用于 Docker 覆盖
    `ENCRYPTION_KEY` / `WEBUI_TOKEN` / `BIND_ADDR` / `PORT` / `DB_PATH` / `TZ` / `CONFIG_FILE`；
    不要为新配置项新增环境变量。`RUST_LOG` 是运行期日志过滤开关（tracing 约定），不属于
    `config.toml` 配置项，也不在「禁止新增环境变量」之列。
11. Cookie 加密密钥默认首次启动自动生成在数据库同目录 `encryption.key`（Unix 权限 0600）并复用，可用环境变量 `ENCRYPTION_KEY` 覆盖；密钥绝不写进 `config.toml` / `config.example.toml`，`encryption.key` 不提交。
12. `WEBUI_TOKEN` 是**可选**的。配置了就强制校验（≥8 字符），不配置则 WebUI 免登录；
    免登录只适合本机或可信内网，README 必须提示不要把这种实例暴露到公网。
13. **前端不得虚构后端没有的能力**。UI 上不出现无法真正工作的按钮或数据。
14. **测试产物只落项目内**。测试与调试生成的文件、代码、文本一律写在项目目录里（优先 `.tools/`、`target/`），
    不得写到系统临时目录、用户目录等项目外位置；一次性产物测试后立即清理，可复用产物可延后补清理。
    细则见 [测试产物与临时文件](#测试产物与临时文件)。

## 技术栈

### 后端

| 层次 | 选型 |
| --- | --- |
| Web | `axum` + `tokio` + `tower-http` |
| 静态资源 | `rust-embed`（嵌入 `static/`） |
| HTTP 客户端 | `reqwest` + `rustls` |
| 数据库 | `rusqlite`（bundled SQLite，`PRAGMA user_version` 迁移） |
| 配置 | `config.toml` + `toml` + `serde` |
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
`index.css` 只放 Tailwind 入口、主题令牌与无法用类表达的全局基础样式；不要手写自定义 utility（`.row-table`、`.tabular` 这类），用内置类（`tabular-nums`、`line-clamp-2`）或任意值类（`h-[4.5rem]`）。

## 配置优先级

从低到高（实现见 `src/config.rs` 的 `Settings::load` / `apply_env_overrides`）：

1. **内置默认值** —— 各结构体的 `Default` 实现（端口 `23386`、`db_path = data/bili.db`、时区 `Asia/Shanghai`）。
2. **`config.toml`** —— 路径由 `CONFIG_FILE` 决定，默认工作目录下的 `config.toml`；文件不存在则自动写入默认配置并继续使用默认值。
   所有结构体都是 `#[serde(default)]`，字段可省略。WebUI 保存时**整份覆盖**该文件。
3. **环境变量覆盖** —— 仅 `ENCRYPTION_KEY`、`WEBUI_TOKEN`、`BIND_ADDR`、`PORT`、`DB_PATH`、`TZ`、`CONFIG_FILE`。
   `PORT` 只替换 `web.bind` 的端口部分。

## 目录结构

```
.
├── src/                      # Rust 主 crate
│   ├── main.rs               # 入口：配置 → 存储 → 调度 → HTTP
│   ├── config.rs             # 配置结构体 + 默认值 + 校验 + config.toml 读写（唯一事实来源）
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

## 前端构建链路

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

> **Windows 本机构建前先判断环境**，详见 [docs/team-build.md](docs/team-build.md)：
>
> | `cargo --version` | 情况 | 做法 |
> | --- | --- | --- |
> | 正常输出版本 | 有全局工具链 | **直接 `cargo ...`**，不需要设任何变量 |
> | 命令不存在 | 无全局工具链 | 注入项目内 `.tools/`（见下），命令加 `rustup run stable-gnu` 前缀 |
>
> 判断依据是 **`cargo --version` 真能跑通**，不是文件是否存在——「有 rustup 但没工具链」会让所有命令失败。
>
> 只有 `.tools/` 时每个新进程需设：
> ```powershell
> $env:CARGO_HOME = "$PWD\.tools\cargo"; $env:RUSTUP_HOME = "$PWD\.tools\rustup"
> $env:PATH = "$PWD\.tools\cargo\bin;$env:PATH"
> $env:TMP = "$PWD\.tools\tmp"; $env:TEMP = "$PWD\.tools\tmp"   # 不设会报 unable to make temporary file
> ```
> 链接器用系统 MSYS2 GCC（`C:\msys64\mingw64\bin`，已在 PATH），**不要设 `CC`/`AR`**。

本地自检 Agent 资产（等价于 CI 的 `agent-assets` 任务）：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-agent-assets.ps1
```

本地运行：

```bash
cargo run --release   # 首次启动自动生成 config.toml 与 data/encryption.key，默认 0.0.0.0:23386
```

## 编码规范

### Rust

- 领域错误用 `thiserror` 定义在 `src/error.rs`；`anyhow` 只用于 `main.rs` 与测试。
- 敏感数据一律用 `Secret` / `CookieJar` 包装，其 `Debug` / `Display` / `Serialize` 输出占位符。
- 日志用 `tracing`，自由文本先过 `redact::scrub()`。
- SQL 只允许「常量 SQL + 参数绑定」，禁止拼接用户输入。
- SQLite 变更必须有 `migrations/` 下新文件并更新 `store/migrations.rs` 的 `MIGRATIONS`。
- 新增 B 站接口必须在 `tests/support.rs` 的 mock 里补路由，并在 `tests/suite/` 加断言。

### 注释与说明文字

- 只写「为什么」与坑，不复述键名；文件头 ≤ 5 行、单键 ≤ 1 行，详见 [.agents/rules/comments.md](.agents/rules/comments.md)。

### 前端

- 组件职责单一；业务逻辑与 UI 分离。
- **不在业务组件里硬编码颜色**，一律用语义化 token（`bg-card`、`text-muted-foreground`、`border-border`）。
- 品牌粉只用于主操作、选中态、重要数据、品牌标识。
- 所有组件必须同时适配 Light / Dark。
- API 请求统一走 `web/src/api/client.ts`，不要在组件里直接 `fetch`。
- 严格 TypeScript，不用 `any`（用 `unknown` + 类型守卫）。
- 避免不必要的 `useEffect`，不滥用 Context。
- 间距节奏：卡片网格 20px、区块 20px、页面内边距 24-28px。
- 圆角阶梯：控件 10px、卡片 14px、浮层 18px（都走 `--radius-*`，不要写死）。
- 字号一律用 **rem**（如 `text-[0.8125rem]` = 13px），不写 `text-[13px]`——尊重用户浏览器字号设置。
- 行高：普通块用 `min-height`；表格行用 `height`（浏览器把 `table-row` 的 `height` 当作最小高度，`min-height` 对 `table-row` 不生效），字号放大时不裁切。
- 层次靠「背景明度差 + 1px 柔和边框 + 极轻阴影」三层，阴影走 `shadow-2xs/ xs/ sm/ md` 令牌。
- 按钮高 36px、图标 16-20px、动画 150-200ms；主按钮可用品牌色渐变与柔和投影。
- 标题与说明用 `text-pretty`（Tailwind 类，对应 `text-wrap: pretty`）；正文行宽上限约 68 字符。

### Windows 命令与编码

本机是 Windows，默认编码不一定是 UTF-8，中文容易变乱码。执行命令时遵守：

- 会话里有 `fl_bash` 时**优先用它**执行命令（按 UTF-8 处理，读中文文件更稳）；
  没有 `fl_bash` 才用 PowerShell。
- 必须用 `Get-Content` 时，**强制带上 `-Encoding UTF8`**。
- 需要 Node 提取文件内容时：

  ```bash
  node -e "process.stdout.write(require('fs').readFileSync(process.argv[1], 'utf8'))" "文件名"
  ```

- **永远不要假设系统默认编码是 UTF-8**。
- PowerShell 里读写含中文的文件，优先用原生方法 `[System.IO.File]::ReadAllText('文件名')`
  或 `[System.IO.File]::ReadAllText('文件名', [System.Text.Encoding]::UTF8)`。

## 测试产物与临时文件

测试和临时验证会留下大量垃圾文件。规则是：**只能生成在项目目录内**，并按生命周期分类处理。

### 生成位置

- 一律写在项目目录内，优先 `.tools/`（已在 `.gitignore`）与 `target/`。
- **禁止**写到系统临时目录（`%TEMP%`、`/tmp`）、用户主目录等项目外位置。
- Rust / Node 的临时目录统一指向项目内：

  ```powershell
  $env:TMP  = "$PWD\.tools\tmp"
  $env:TEMP = "$PWD\.tools\tmp"
  ```

- 测试代码用 `tests/support.rs` 的 `project_temp_dir()`，不要直接用 `tempfile::tempdir()`
  —— 后者会落到系统临时目录。

### 生命周期

| 类型 | 例子 | 处理 |
| --- | --- | --- |
| 一次性 | 冒烟数据库、单次验证脚本、临时提交信息、构建日志 | 测试结束**立即删除** |
| 可复用 | 基线数据、版本对比截图、工具链 | 可保留，但放项目内固定位置并登记用途 |

- 一次性产物不得留在工作区过夜；收尾时统一清理。
- 可复用产物要能说出「谁还会用、放在哪」，说不清就按一次性删掉。

### 配置与数据隔离

- 冒烟测试**不得**指向真实 `config.toml` 与 `data/bili.db`，必须用独立的配置路径与数据库文件，
  避免测试值覆盖用户配置（曾发生过：测试把 `db_path` 改成冒烟库、弹幕内容写成测试文本）。
- 测试产生的数据库、Cookie、截图同样受「安全规则」约束，不得提交。

## B 站 API 规则

详见 [.agents/rules/bilibili-api.md](.agents/rules/bilibili-api.md)。

- 先查后做：`/x/web-interface/nav` 与 `/x/member/web/exp/reward` 查进度；
  `/x/web-interface/coin/today/exp` 用于投币前精确计算。
- 任务间加入可配置随机延迟（`network.delay_min_secs` / `delay_max_secs`）。
- 单账号任务串行；多账号由信号量限制并发（`schedule.max_concurrency`，1–8）。
- CSRF 只从 Cookie 的 `bili_jct` 取，禁止打印。
- **付费/破坏性任务默认关闭**：B 币券充电、批量取关、直播间弹幕。

## 安全规则

详见 [.agents/rules/security.md](.agents/rules/security.md)。

- Cookie 必须 AEAD 加密后入库；数据库不允许出现明文 Cookie。
- Cookie 加密密钥默认自动生成在数据库同目录 `encryption.key`（Unix 0600），也可用环境变量 `ENCRYPTION_KEY` 覆盖；密钥文件内容非法、写入失败或环境变量格式错误时拒绝启动，并给出明确提示。
- `WEBUI_TOKEN` 配置了就强制校验：`Authorization: Bearer` / `X-Webui-Token` 或会话 Cookie；
  写操作还需 CSRF 双提交。
- **API 返回的凭据一律脱敏**：`notify.*` 的 token 类凭据与 `web.token` 都返回 `__KEEP__` 占位符；
  提交 `__KEEP__` 表示不修改，空串表示清空。
- 静态资源路径必须经过 `sanitize_asset_path()`。

## 许可证规则

详见 [.agents/rules/license.md](.agents/rules/license.md)。

- 仓库根目录 `LICENSE` 必须是 AGPL-3.0 全文。
- 修改版本若通过网络提供服务，必须按第 13 条提供完整对应源码。
- 不得移除源码或页面页脚的许可证声明。
- README 必须保留「非官方项目、风险自负」免责声明与 AGPL 合规说明。

## Agent 工作流

1. 开始前阅读 [.agents/rules/](.agents/rules/) 下全部规则文件（含 [communication.md](.agents/rules/communication.md)），并先把用户的白话需求转成专业术语 + 技术规格（`scope`、`constraint`、`edge case`、`acceptance criteria`）；聊天与内部思考用中文，专业术语保留英文。
2. 先给出实施计划与里程碑，不要一次性生成无法审查的大段代码。
3. 优先完成最小闭环：扫码登录 → 保存账号 → 手动运行 → 任务执行 → SSE 日志。
4. 每个阶段列出变更文件清单与验证命令。
5. 提交前按 [.agents/checklists/security.md](.agents/checklists/security.md) 与
   [.agents/checklists/release.md](.agents/checklists/release.md) 自查。
6. 不得提交真实密钥、Cookie、数据库文件、`data/` 内容、`.env`、`config.toml`。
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
- 扫码登录后重启容器，账号仍在（数据在默认命名卷 `bili-routine-rs-data` 的 `/data/bili.db`）。
- 配置改动能通过 WebUI 保存并热生效（写 `config.toml`，Cron 与任务开关立即生效）。
- **所有页面在 Light / Dark 两套主题下都验证过**，无颜色错乱、无对比度不足。
- 移动端（≤640px）布局可用：侧边栏抽屉、表格可横向滚动或切卡片。
- 日志与数据库中没有明文 Cookie。
- `config.toml` 与 `config.example.toml` 中不含任何真实密钥。
- `LICENSE` 为 AGPL-3.0 全文；README 含 AGPL 说明与免责声明。
- 新增或修改的行为都有对应测试。
