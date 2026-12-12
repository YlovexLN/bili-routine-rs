# 交接文档（HANDOFF）· 历史快照

> **本文件是历史快照，不是当前事实来源。**
> 内容停留在 2026-12 的那一轮会话（任务还是 10 个、测试基线 196）。
> 当前的目录结构、规范与任务清单以 [AGENTS.md](../AGENTS.md) 与仓库代码为准；
> 阅读时请把这里当作「当时为什么这么设计」的背景说明，不要按它执行命令。
>
> 给**新会话 / 新模型**：先读 [AGENTS.md](../AGENTS.md)，再按需回看本文。

---

## 一分钟速览

| 项 | 值 |
| --- | --- |
| 项目 | bili-routine-rs —— B 站多账号每日任务自动化平台 |
| 后端 | Rust + Axum + rusqlite，单二进制 |
| 前端 | React 18 + TypeScript + Vite + **Tailwind v4** + shadcn/ui |
| 端口 | `23386`（宿主机 = 容器） |
| 配置 | `config.toml`（工作目录），密钥只走环境变量 |
| 测试 | **196 个全部通过**（lib 137 / daily_tasks 30 / web_api 13 / web_features 12 / notify 4） |
| 二进制 | 约 9.1 MB，空闲内存约 9-13 MB |
| 许可证 | AGPL-3.0-only |

---

## 第一步：本机构建环境

### ⚠️ 先判断这台机器是哪种情况

**动手前先跑这两条，根据结果选分支：**

```powershell
cargo --version      # 能正常输出版本号？
rustup show          # 有 active toolchain 吗？
```

| 结果 | 情况 | 怎么做 |
| --- | --- | --- |
| `cargo --version` 正常输出 | **有全局工具链** | 用**分支 A**，什么都不用设 |
| 报「不是内部或外部命令」 | 无全局工具链 | 用**分支 B**（项目内 `.tools/`） |
| 有 `rustup` 但 `rustup show` 说 `no active toolchain` | **装了一半的残废安装** | 先修好全局（`rustup default stable-x86_64-pc-windows-gnu`），或按分支 B 走 |

> 判断依据必须是 **`cargo --version` 真能跑通**，不能只看文件存不存在。
> 「有 rustup.exe 但没有工具链」会让所有 cargo 命令失败——本机就踩过这个坑（下载了 1.7 GB 但没生成 shim）。

### 分支 A：有全局工具链（别人的电脑通常是这种）

**不需要设任何环境变量**，直接：

```powershell
cd E:\Code\bili-routine-rs
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

如果 `TMP`/`TEMP` 正常（大多数机器如此），不用管。若遇到
`unable to make temporary file: Permission denied`，再补一句：

```powershell
$env:TMP = "$PWD\.tools\tmp"; $env:TEMP = "$PWD\.tools\tmp"
```

### 分支 B：只有项目内 `.tools/`（本机现状）

Rust 工具链在项目的 `.tools/`（已 gitignore，不存在于仓库）：

| 组件 | 位置 |
| --- | --- |
| Rust 工具链 | `.tools/rustup` + `.tools/cargo` → `stable-x86_64-pc-windows-gnu` |
| 链接器 | **系统 MSYS2 GCC**（`C:\msys64\mingw64\bin`，已在 PATH） |

**每个新 PowerShell 进程都要执行：**

```powershell
cd E:\Code\bili-routine-rs
$env:CARGO_HOME  = "$PWD\.tools\cargo"
$env:RUSTUP_HOME = "$PWD\.tools\rustup"
$env:PATH        = "$PWD\.tools\cargo\bin;$env:PATH"
$env:TMP  = "$PWD\.tools\tmp"    # ← 不设会报 unable to make temporary file: Permission denied
$env:TEMP = "$PWD\.tools\tmp"    # ←
```

然后所有命令加 `rustup run stable-gnu` 前缀：

```powershell
rustup run stable-gnu cargo fmt --all
rustup run stable-gnu cargo clippy --all-targets --offline -- -D warnings
rustup run stable-gnu cargo test --workspace --offline
rustup run stable-gnu cargo build --release --offline
```

**不要设 `CC` / `AR` / `CARGO_TARGET_..._LINKER`** —— 系统 GCC 会被自动发现，
手动指定反而会覆盖自动探测。若环境里有这些变量，先清掉：

```powershell
Remove-Item Env:CC, Env:AR, Env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER -ErrorAction SilentlyContinue
```

### 关于 `--offline`

- **分支 B 必须加**：`.tools/` 里的依赖缓存是完整的，加 `--offline` 避免联网等待。
- **分支 A 可以不加**：全局 cargo 能正常联网拉依赖。
- 需要新增依赖时（无论哪个分支），先跑一次**不带** `--offline` 的 `cargo fetch`。

### 启动服务

```powershell
Get-Process bili-routine-rs -ErrorAction SilentlyContinue | Stop-Process -Force
$env:ENCRYPTION_KEY = ('ab' * 32)     # 仅本机测试用，真实使用请用 openssl rand -hex 32
Start-Process .\target\release\bili-routine-rs.exe
# 或双击 start.bat
```

> `cargo build --release` 前**必须**先停掉运行中的服务，否则报 `failed to remove ...exe`。

## 前端构建链路（最容易搞错的地方）

**前端产物提交进仓库**（`static/`），Rust 构建不依赖 Node。改前端后必须：

```powershell
cd web
pnpm exec vite build      # 产物 → ../static/
cd ..
cargo build --release     # rust-embed 才会嵌入新资产
```

只跑 `vite build` 不跑 `cargo build`，页面上看到的还是旧版。

**Tailwind v4 没有 `tailwind.config.js`** —— 主题在 `web/src/index.css` 的 `@theme inline` + `:root`/`.dark` 里。
新增颜色必须同时写亮/暗两套值并映射 `--color-*`，否则类名**静默不生成**（不报错，只是没样式）。

---

## 当前功能状态

### 已完成

**后端任务（8 个，清单以 `src/config.rs` 的 `TasksConfig` 为准）**

| id | 任务 | 默认 |
| --- | --- | --- |
| `daily` | 登录检查 / 模拟观看 / 分享 / 投币 | 开 |
| `live_medal` | 直播粉丝牌：点亮 + 按牌子直播间发弹幕 / 点赞 | 开（弹幕与点赞默认关） |
| `vip_sign` | 大会员大积分签到 | 开 |
| `vip_privilege` | 大会员权益领取 | 开 |
| `manga` | 漫画签到 | 开 |
| `silver2coin` | 银瓜子换硬币 | 开 |
| `unfollow` | 批量取关 | **关** |
| `charge` | B 币券充电 | **关** |

**页面（7 个）**：总览 `/`、账号管理 `/accounts`、每日任务 `/tasks`、任务调度 `/schedule`、执行日志 `/logs`、系统设置 `/settings`、登录 `/login`

**后端能力**：扫码登录、Cookie 手动添加、批量导入、账号分组、失败重试、执行耗时、SSE 实时日志、7 渠道推送通知

### 未做 / 已知限制

| 项 | 说明 |
| --- | --- |
| 粉丝牌点赞 | 已实现 `likeReportV3`，但**无官方文档**（bilibili-API-collect 已于 2026-01 被律师函关停）。已实测路径存在；裸请求返回 `-352` 风控，真实账号下不保证成功，失败一律按跳过处理 |
| 粉丝牌挂时长、天选时刻 | 需要长连接心跳刷时长 / 接口无文档，未实现 |
| 账号级直播签到 | 原 `live_sign` 任务（`WebGetSignInfo`/`DoSign`）已随任务合并**移除**——它是账号级月度活动，与「按粉丝牌直播间签到」不是一回事，且官方已下线 |
| 语言切换（i18n） | 项目只有中文，设置页用 EmptyState 明示"后端暂未支持" |
| 单任务手动执行 | 后端只有按账号触发，日志页"运行"实际是跑该账号全部任务（UI 已如实说明） |
| 数据导出 / 清理 | 无接口，设置页明示暂未支持 |
| **Docker 构建** | **从未实际执行过**（本机无 Docker） |
| **CI** | 仓库已于 2026-12-01 建好 `.git` 并推送到 GitHub，但**从未在 GitHub 上实际跑过** |
| **真实账号全链路** | 扫码 → 执行 → SSE 推流，**没用真实账号跑过** |

---

## 关键决策（不要推翻）

1. **前端不用 react-router** —— 用自研极简 history 路由（`web/src/components/layout/router.tsx`）。
2. **前端不引入第二套框架** —— 只用 React，不用 Vue/Svelte。
3. **前端不虚构后端能力** —— 规格明确禁止。做不到的功能用 `EmptyState` 说明，不放假按钮。
4. **品牌名是 `bili-routine-rs`**，不是 BiliTask（中途改过一次，已改回）。
5. **`bilitask-*` 是 localStorage key，不要改** —— 改了会丢用户已存的主题/侧边栏状态。
6. **AniBT UI 曾引入又移除** —— 用户觉得"没区别"，已回退到标准 shadcn + 自己的 B 站粉主题。
7. **`web.token` 和 `notify.*` 都脱敏** —— API 返回 `__KEEP__`，提交 `__KEEP__` 表示不改。

---

## 踩过的坑（省你几个小时）

### 构建

- **`TMP`/`TEMP` 不设** → 链接器报 `unable to make temporary file: Permission denied`
- **`cargo build` 时服务在跑** → 删不掉 exe
- **PowerShell `Select-Object -Last N` 截取 cargo 输出** → 编译错误被截掉，误以为成功。定位错误用
  `cargo check --message-format=short 2>&1 | Select-String 'error'`
- **PowerShell 的 `-replace` 会吃掉 `$1` 反向引用、破坏中文编码** → 改文件用 Python 脚本，不要用 PS 字符串替换

### 前端

- **Tailwind v4 类名静默失效** —— 用了不存在的类不报错，只是没样式。改完必须验证：
  ```powershell
  $css = Get-Content static\app-*.css -Raw
  $css -match '\.your-class'
  ```
- **暗色主题里容器背景要"比页面底亮"，不是更暗** —— 用 `bg-card`（#181A21）而非 `slate-950`，否则视觉凹陷、文字发灰
- **不要硬编码颜色** —— 一律用语义 token（`bg-card`/`text-muted-foreground`/`border-border`），否则亮暗切换必出问题
- **TanStack Table 是 v9 不是 8.x** —— API 完全不同：`useTable`（非 `useReactTable`）、
  `table.FlexRender` 组件、`enableColumnFilter`（非 `enableFiltering`）、列数组必须 `helper.columns([...])` 包裹
- **`vite.config.ts` 设了 `emptyOutDir: true`** —— 每次 build 会清空 `static/`，favicon 放在 `web/public/`

### 后端

- **新增可配置项**：必须同时改 `src/config.rs` 结构体默认值 + 校验、`config.example.toml`、
  前端 `web/src/api/types.ts`，否则前后端字段对不上
- **SQLite 变更**：在 `migrations/` 加新文件，并登记进 `src/store/migrations.rs` 的 `MIGRATIONS`（只追加）
- **新增 B 站接口**：必须在 `tests/support.rs` 的 mock 补路由 + `tests/suite/` 加断言

---

## 验收基线

改完任何东西，这四条必须全绿：

```powershell
rustup run stable-gnu cargo fmt --all -- --check                      # 0
rustup run stable-gnu cargo clippy --workspace --all-targets --offline -- -D warnings   # 0
rustup run stable-gnu cargo test --workspace --offline                # 196 passed
cd web; pnpm exec tsc --noEmit                                        # 0
```

视觉改动还要用 CDP 截图确认**亮/暗两套**都正常。已有截图在 `docs/ui-shots/`。

---

## 目录速查

```
src/                 Rust 主 crate
  config.rs          配置结构（唯一事实来源）
  bilibili/          B 站 API 客户端
  tasks/             任务执行器
  scheduler/         Cron 调度 + 事件总线
  store/             SQLite（account/logs/migrations）
  web/               路由、认证、API、SSE、SPA 外壳
web/                 前端工程（React + Vite）
  src/components/ui/ shadcn 组件
  src/components/layout/ AppSidebar / AppHeader / router
  src/pages/         7 个页面
  src/index.css      Tailwind v4 主题（CSS 变量）
static/              前端构建产物（提交进仓库，不要手改）
docs/ui-shots/       亮暗主题截图
.agents/             AI 代理规则/提示词/清单
```

---

## 新会话开场建议

把下面这段直接发给新会话：

> 项目在 `E:\Code\bili-routine-rs`。先读 `AGENTS.md` 和 `docs/handoff.md`（历史快照），
> 按 AGENTS.md 里的环境设置跑一遍 `cargo test` 确认基线，
> 然后再开始我要做的事：<你的需求>

这样新会话不需要重读历史对话，也不会在环境上浪费时间。
