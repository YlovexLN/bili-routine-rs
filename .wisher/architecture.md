# 架构决策记录

> 本文件只记录**已被用户确认**的决策。未确认的内容一律放 `audit-2026-12-21.md` 的"未决"章节，不得在提示词里当既定事实引用。

---

## D-01｜任务配置 UI 形态：单页 `/tasks` + 展开行（方向 A）

**状态**：已决（2026-12-21，用户选定方向 A）
**原冲突**：见 `audit-2026-12-21.md` 的 B3 —— 文档声称 8 个 `/tasks/<id>` 独立页面，代码实际只有 1 个 `/tasks` 页。

### 结论（不可再改）

1. **`/tasks` 是唯一的任务配置页面**。8 个任务在同一页以行内开关 + 展开行编辑参数呈现。
2. **不新增 `/tasks/<id>` 页面路由**，不做深链、不做重定向。
3. **后端 `/api/tasks/:id`（GET/POST）保持不变** —— 那是 API 路径，与页面 URL 无关，不在此次修正范围。
4. 访问 `/tasks/<id>` 走 SPA 默认的"页面不存在"（`App.tsx` 的 `default` 分支），这是预期行为，不算缺陷。

### 代码事实（依据）

- `web/src/App.tsx:59-74`：`switch (pathname)` 仅含 `/tasks`，其余落 `NotFoundPage`。
- `web/src/pages/TasksPage.tsx:83-360`：`TASK_META` / `TASK_FIELDS` 定义 8 个任务的展示元数据与字段；页面用 `expanded` 状态控制展开行（`TasksPage.tsx:460`）。
- `web/src/components/layout/router.tsx:92-102`：`useParams()` 已实现但全仓库无调用方。
- `src/web/mod.rs:81-89`：`protected_pages` 只有 `/tasks`，其余路径靠 `fallback(spa::spa_index)` 返回 SPA 外壳，前端再渲染 404 页。

### 需要修正的文档 / 注释 / 死代码（全部是"让文档追上代码"）

| # | 位置 | 现状 | 改为 |
| --- | --- | --- | --- |
| 1 | `src/config.rs:64` | 注释："每个任务在 WebUI 有独立页面（`/tasks/<id>`）" | 改为"所有任务在 WebUI 的 `/tasks` 页统一配置（行内开关 + 展开行编辑参数）" |
| 2 | `config.example.toml:57` | 注释："在 WebUI 的 /tasks/<id> 页里改" | 改为"在 WebUI 的 /tasks 页里改" |
| 3 | `README.md:106` | "（或在 `/tasks/silver2coin` 页关掉）" | 改为"（或在 `/tasks` 页的「银瓜子换硬币」一行关掉）" |
| 4 | `README.md:236-251` | 第 236 行已正确描述单页；第 240-251 行的"页面"列却给出 `/tasks/<id>` URL，且第 240 行称"页面 URL 的最后一段 = 任务 id" | 删除"页面"列或统一改为 `/tasks`；第 240 行改为"8 个任务 id（= `config.toml` 里的段名 = `/api/tasks/:id` 的 `:id`）" |
| 5 | `README.md:414` | 页面类接口列表含 `/tasks/:id` | 删除 `/tasks/:id`，只留 `/tasks` |
| 6 | `README.md:521` | "WebUI：`/tasks/<id>` 的任务页字段（`web/pages.rs`）或 `/settings` 的设置页" | 改为"WebUI：`/tasks` 页的任务字段（`web/src/pages/TasksPage.tsx` 的 `TASK_META` / `TASK_FIELDS`）或 `/settings` 的设置页"（同时修掉 D3 的过期指向） |
| 7 | `.agents/checklists/release.md:31-34` | 要求"每个任务页 `/tasks/<id>` 能打开并保存（8 个 id 全试一遍）" | 改为"`/tasks` 页上 8 个任务都能开关并展开保存；保存后 `config.toml` 对应的 `[tasks.<id>]` 段确实变化且无需重启" |
| 8 | `.agents/rules/rust.md:65-66` | 要求"在 `web/api/settings.rs` 的 `task_value` / `apply_task_patch` 与 `web/pages.rs` 的字段描述里登记" | 把 `web/pages.rs` 改为 `web/src/pages/TasksPage.tsx` 的 `TASK_META` / `TASK_FIELDS` |
| 9 | `web/src/components/layout/navigation.ts:22,40` | 注释举例 `/tasks/daily`；`/tasks` 项带 `matchPrefix: true` | 删除过时注释与 `/tasks` 的 `matchPrefix`（若 `matchPrefix` 已无其它使用者，一并删除该字段及其判断分支） |
| 10 | `web/src/components/layout/router.tsx:92-102` | `useParams()` 无调用方 | 删除该函数（确认无 import 引用后） |
| 11 | `.agents/checklists/release.md:63,65` | 第 63 行残留 `WEBUI_TOKEN → WEBUI_TOKEN` 的失效改名说明；第 65 行只列 `agent-assets`、`test`、`docker` 三个 job | 第 63 行删掉该条失效改名；第 65 行补上 `frontend`（CI 实际有 4 个 job：`agent-assets` / `test` / `frontend` / `docker`） |

> 注意：第 8 条与第 6 条是同一处过期指向（D3）的两个副本，必须一起改，否则文档继续互相矛盾。

### 验收

- 全仓库 `grep -rn "/tasks/<id>"` 与 `grep -rn "/tasks/"`（排除 `/api/tasks/`、`/tasks/status`）无"页面 URL"语义的残留。
- `grep -rn "useParams" web/src` 无结果（若按第 10 条删除）。
- `cd web && pnpm exec tsc --noEmit` 通过；`pnpm exec vite build` 后 `static/` 与源码同步。
- `cargo fmt --all -- --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 通过（纯文档与前端死代码清理，不应改动任何后端行为）。
- CI 四个 job（`agent-assets` / `test` / `frontend` / `docker`）全绿。

### 明确不做

- 不新增 `/tasks/:id` 路由或深链兼容层。
- 不改 `src/web/mod.rs` 的页面路由表（`fallback(spa::spa_index)` 保持现状）。
- 不动 `/api/tasks/:id` 的请求/响应契约。
- 不顺手重构 `TasksPage.tsx` 的 UI 结构。
