# PRD｜先修现状：基线收口与一致性修复

> 状态：**已确认（2026-12-21，用户触发「输出提示词」并按文末默认值执行）**。
> 来源：用户 2026-12-21 在审计会话中选择「先修现状」+ 方向 A（`.wisher/architecture.md` D-01）。
> 相关文档：`.wisher/audit-2026-12-21.md`（问题清单）、`.wisher/architecture.md`（已决契约）。

---

## 1. 目标

把当前工作区从"大量未提交改动 + 验收基线从未跑过 + 文档与实现多处漂移"的状态，收口成一个**干净、可验证、文档追上代码**的起点。

具体交付三件事：

1. **收口现有未提交改动**（约 48 个修改/删除 + 4 个新文件，见 `docs/handoff-2026-12-21.md:60-63`），完成提交与推送；
2. **让 CI 验收基线第一次真正跑绿**（`agent-assets` / `test` / `frontend` / `docker` 四个 job）；
3. **修掉已确认的一致性缺陷**：方向 A 的文档/注释/死代码修正（D-01）、过期文档指向（D3/D8）、发布检查表失效项（D2）、`.env.example` 与硬性约束第 10 条的冲突（D5）、`PROJECT-CARDS.md` 失效指针（D6）、以及唯一已确认的逻辑缺陷——"今日已完成"按 UTC 日界计算（D4）。

## 2. 非目标（明确不做）

- 不新增任何 B 站任务、不改任何任务执行逻辑（D4 的日期口径除外）。
- 不新增 `/tasks/:id` 路由或深链兼容（方向 A 已定）。
- 不动 `/api/tasks/:id` 的请求/响应契约。
- 不重构 `TasksPage.tsx` UI、不调整视觉、不改 `static/` 的构建配置。
- 不新增环境变量、不新增 `config.toml` 字段。
- 不部署 Ubuntu、不发布新版本、不打 tag。
- 不做 D7（CI 增加前后端字段一致性校验）——除非用户在待确认项里要求一起做。

## 3. 现状证据（均为只读探查所得）

| 证据 | 位置 |
| --- | --- |
| 48 个文件改动未 commit；`fmt/clippy/test/build` 未跑；CI 从未在 GitHub 实际跑过 | `docs/handoff-2026-12-21.md:60-63` |
| 工作区当前 `static/` 为 `app-B6sTBy1I.css` + `app-CUsJ8Swr.js`，`index.html` 已引用这两个产物 | `static/index.html:36-37` |
| 任务"独立页面"的三处冲突 | 见 `.wisher/audit-2026-12-21.md` B3 与 `.wisher/architecture.md` D-01 |
| "今日已完成"用 UTC 日界，而时区默认为 `Asia/Shanghai` | `src/web/api/tasks.rs:39`；`src/config.rs:412`；`src/scheduler/runner.rs:199` |
| `.env.example:40` 有 `RUST_LOG`，但 `AGENTS.md` 硬性约束第 10 条只允许 7 个环境变量；`Dockerfile:65` 与 `docker-compose.yml:31` 也使用 `RUST_LOG` | `.env.example:40`、`Dockerfile:65`、`docker-compose.yml:31` |
| `PROJECT-CARDS.md:1` 的 `next=R11,F1,Q1,T23` 指向不存在的条目 | `PROJECT-CARDS.md:1` |
| `Dockerfile:4-10,17` 仍描述 askama 模板、`static/app.css`、`static/vendor/motion.min.js`、`src/templates/icons.html`，这些文件已不存在 | `Dockerfile:4-10` |
| `.agents/checklists/security.md:56` 仍提 `static/vendor/` | `.agents/checklists/security.md:56` |
| `release.md:63` 残留失效的 `WEBUI_TOKEN → WEBUI_TOKEN` 改名说明；`:65` 只列 3 个 CI job，实际有 4 个 | `.agents/checklists/release.md:63,65` |
| `useParams()` 已实现但全仓库无调用方 | `web/src/components/layout/router.tsx:92-102` |

## 4. 工作项清单

### W1｜基线核对与收口（Phase 1）

- 核对 `git status` / `git diff --stat` 与 `docs/handoff-2026-12-21.md` 第 2 节的描述是否一致；把**不在交接文档里的意外改动**单独列出来，不混进修复提交。
- 确认 `static/` 与 `web/src/` 同步：按 `web/` 执行 `pnpm exec tsc --noEmit` 与 `pnpm exec vite build`，`git diff -- static/` 必须为空、`static/` 不得有未跟踪新文件。
- 跑基线：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo build --release`（按 `PROJECT-CARDS.md` R1/R2：本机无全局工具链时用 `.tools/` + `rustup run stable-gnu` + `--offline`；若环境不允许本机跑，则由推送后的 CI 验证，**不得把未跑过的检查报为通过**）。
- 把现有未提交改动按主题整理为若干提交（小步提交：一次提交只做一件事），推送 `origin/main`，记录 CI run 结果。

**退出条件**：工作区干净；CI 四个 job 全绿，或已定位并记录具体失败项。

### W2｜方向 A 文档/注释/死代码修正（Phase 2，D-01 共 11 项）

完整逐行清单见 `.wisher/architecture.md` D-01 的表格。要点：

- `src/config.rs:64`、`config.example.toml:57`、`README.md:106,236-251,414,521`、`.agents/checklists/release.md:31-34,63,65`、`.agents/rules/rust.md:65-66` 全部改为"单页 `/tasks` + 展开行"的表述。
- `web/src/components/layout/navigation.ts:22,40` 删除 `/tasks/daily` 过时注释与 `/tasks` 的 `matchPrefix`（若无其它使用者则一并删除该字段及判断分支）。
- `web/src/components/layout/router.tsx:92-102` 删除无人调用的 `useParams()`。
- **必须**：改完前端后执行 `pnpm exec tsc --noEmit` 与 `pnpm exec vite build`，并提交同步后的 `static/` 产物（CI 的 `frontend` job 会检查 diff 与未跟踪文件）。

### W3｜过期指向与发布清单（Phase 2，D2/D3/D8）

- D-01 表格中的第 6、8 项已覆盖 D3；D2/D8 按 D-01 第 11 项 + 以下补充：
  - `Dockerfile:4-10,17` 的头部注释改为描述当前 React SPA + Vite 产物（`static/index.html` + `static/app-*.js` + `static/app-*.css` 及图标），删除 askama / `static/app.css` / `static/vendor/motion.min.js` / `src/templates/icons.html` 的描述；**不改 Dockerfile 的任何指令**。
  - `.agents/checklists/security.md:56` 的 `static/vendor/` 条目改为对当前 `static/` 构建产物的表述（或删除该条，若 `static/vendor/` 确已不存在——全仓库 grep 结果仅剩该处引用）。
  - `PROJECT-CARDS.md:1` 的 `next=` 指针同步为当前最大编号 + 1，或删除该注释行。

### W4｜D5：`.env.example` 与硬性约束第 10 条对齐（Phase 2）

两条路线二选一（**推荐 A**）：

- **A（推荐）**：在 `AGENTS.md` 硬性约束第 10 条显式注明 `RUST_LOG` 是运行期日志过滤开关（tracing 约定），不属于 `config.toml` 配置项，不在"禁止新增环境变量"之列；`.env.example` 补一句 `BIND_ADDR` / `CONFIG_FILE` 的说明或注明"仅 Docker 覆盖用，见 docker-compose"。
- **B**：把 `RUST_LOG` 从 `.env.example` 删除，并在 `docker-compose.yml:31` 与 `Dockerfile:65` 保持默认 `info` 不动（需在文档说明日志级别不可调）。

### W5｜D4：修正"今日已完成"的日界口径（Phase 2，唯一逻辑修复）

- **问题**：`src/web/api/tasks.rs:39` 用 `Utc::now().format("%Y-%m-%d")` 生成日前缀，而 `logs::completed_today()`（`src/store/logs.rs:161-173`）用 `created_at LIKE 'YYYY-MM-DD%'` 过滤；`created_at` 存 UTC 文本。北京时间 00:00–08:00 会查成"前一天"。
- **要求**：
  1. 改为按 `Settings::load()?.tz()?` 的**本地日界**计算 `[day_start_utc, day_end_utc)` 区间，查询改成区间比较（`created_at >= ? AND created_at < ?`），不再用 `LIKE` 前缀；`Settings::load()` 失败按现有 `AppResult` 语义返回错误（`status` handler 已有 `AppResult` 返回类型）。
  2. `logs::completed_today()` 的签名与调用方同步修改；更新 `src/store/logs.rs` 内已有单测，并补充至少 1 个"UTC 日界与本地日界不同"的边界测试（例如本地 2026-12-21 00:30 对应 UTC 2026-12-20 16:30，能查到本地 2026-12-21 00:10 写入的记录）。
  3. 不改前端、不改 API 响应字段名、不改 `runs` 表逻辑。
- **验收**：`cargo test --workspace` 通过；总览/任务页在本地时区 00:00–08:00 期间能正确显示当天完成状态（以单测覆盖为准，不依赖真实账号）。

### W6｜最终验证与收尾（Phase 3）

- 重新跑完整验收：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo build --release`；前端 `pnpm exec tsc --noEmit`、`pnpm exec vite build` 且 `static/` 同步。
- 推送后等 CI 四个 job 全绿；失败按报错修复，不得放宽校验或删除断言。
- 按 `.agents/checklists/security.md` 与 `.agents/checklists/release.md` 自查。
- 一次性产物清理（`.tools/` 临时文件、测试库等），不把临时文件留到工作区过夜。
- 更新 `PROJECT-CARDS.md` 记录本轮任务（如执行会话具备该工具）。

## 5. 契约（不可协商）

- 遵守 `AGENTS.md` 全部硬性约束与 `.agents/rules/{rust,security,bilibili-api,license}.md`。
- 配置唯一事实来源 `src/config.rs`；不新增环境变量（D5 走方案 A 时只是文档澄清）。
- 凭据脱敏双向契约（`masked()`/`unmask()`）不变。
- 前端产物必须重新构建并与源码一起提交；不得手改 `static/`。
- 不允许 `unwrap()`/`expect()` 处理外部输入；SQL 常量 + 参数绑定；不打印 Cookie/密钥。
- 不修改 `.github/workflows/ci.yml` 的检查强度（若 CI 失败，修代码而不是降标准）。
- 测试不得访问真实网络；测试产物只落项目内（`tests/support.rs` 的 `project_temp_dir()`）。

## 6. 验收标准（汇总）

1. 工作区干净，无未提交改动；无未跟踪的临时产物。
2. CI 的 `agent-assets` / `test` / `frontend` / `docker` 四个 job 全绿。
3. `grep -rn "/tasks/<id>"`、`grep -rn "useParams" web/src` 无"页面 URL"语义残留（完整判定见 `.wisher/architecture.md` D-01「验收」）。
4. `grep -rn "askama\|templates/icons\|static/vendor"` 在 `Dockerfile` / `.agents/` 无残留。
5. 新增/修改的行为（D4）有对应测试，且 `cargo test --workspace` 通过。
6. `git diff -- static/` 为空、`static/` 无未跟踪文件（构建后）。
7. 日志、数据库、提交中无明文 Cookie/密钥。

## 7. 已确认的边界（2026-12-21）

1. **D4 与 D7 的范围**：D4（"今日已完成"时区修复）本轮**做**；D7（CI 增加 `config.example.toml` 任务段 ↔ `TASK_IDS` 一致性校验）本轮**不做**。
2. **授权执行会话 commit 并 push 到 `origin/main` 后等 CI 变绿**：**是**。验收以 CI 四 job 全绿为准，未跑过的检查不得报为通过。
3. **方向 A**（`/tasks` 单页 + 展开行为最终形态）：已确认，见 `.wisher/architecture.md` D-01。

## 8. 阶段划分（待确认后即可转成执行提示词）

| 阶段 | 内容 | 退出条件 |
| --- | --- | --- |
| Phase 1 | W1 基线核对、前端产物同步确认、现有改动分主题提交与推送 | 工作区干净；CI 结果已知（全绿或定位具体失败） |
| Phase 2 | W2/W3/W4/W5 一致性修复与 D4 逻辑修复 + 单测 | 本机 `fmt/clippy/test` 全绿；前端类型检查与构建通过且 `static/` 同步 |
| Phase 3 | W6 全量验收、推送、CI 四 job 全绿、清单自查与收尾 | CI 四 job 全绿；工作区干净 |
