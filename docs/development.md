# 开发

## 本地运行与测试

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run   # 首次启动自动生成 config/config.toml 与 data/encryption.key，默认监听 0.0.0.0:23386
```

目录结构与编码规范见 [`AGENTS.md`](../AGENTS.md)。

- 集成测试使用**本地 mock** 的 B 站服务端（`tests/support.rs`），不会访问真实接口。
- 单元测试在各自模块内（`#[cfg(test)] mod tests`）与 `src/selftests/`。
- 前端产物在 `static/`，由 Vite 生成；依赖清单见 `web/package.json` 与 `web/pnpm-lock.yaml`。
- 测试与构建脚本都不需要联网（依赖已固定，见 `Cargo.lock`）。
- `.vscode/` 里已备好 rust-analyzer 设置、构建/测试/运行任务与调试配置；调试用的 `ENCRYPTION_KEY` / `WEBUI_TOKEN`（可选）从**你自己的环境变量**读取，不会写进仓库；不设置 `ENCRYPTION_KEY` 时会自动生成到 `data/encryption.key`。
- 在本机（Windows）构建与测试前，先按 [`team-build.md`](team-build.md) 设置本地工具链环境变量（`.tools/` 缓存、`rustup run stable-gnu`、`--offline`）。
- CI 同款校验脚本可直接在仓库根运行：

  ```bash
  bash scripts/ci/check-agent-assets.sh   # AGENTS.md / .agents / LICENSE / 凭据扫描
  bash scripts/ci/smoke-test-docker.sh    # 需要本地 Docker，镜像标签默认 bili-routine-rs:ci
  ```

## 前端开发

WebUI 是 **React 18 + TypeScript** 单页应用，用 Vite 6 构建；产物输出到 `static/`，由 `rust-embed` 编进二进制，因此**本地构建 Rust 时不需要 Node**。Docker 镜像构建会额外经过一个 Node 阶段现场构建前端并覆盖 `static/`。

| 用途 | 选型 | 说明 |
| --- | --- | --- |
| 框架 | React 18 + TypeScript（严格模式） | 源码在 `web/src/` |
| 构建 | Vite 6，`base=/assets/` | 产物直接输出到 `../static/` |
| 样式 | Tailwind CSS **v4** | CSS-first 配置，**没有** `tailwind.config.js` |
| 组件 | shadcn/ui | 源码在 `web/src/components/ui/` |
| 图标 | Lucide React | — |
| 路由 | 自研极简 history 路由 | `web/src/components/layout/router.tsx`，不用 react-router |

主题令牌定义在 `web/src/index.css` 的 `@theme inline` 里，是 CSS 变量而不是 JS 配置。新增颜色必须同时写 `:root` 与 `.dark` 两套值并在 `@theme inline` 映射 `--color-*`，否则 Tailwind 不会生成对应类名。

### 为什么产物要提交

`static/` 作为仓库内的前端产物继续跟踪，用于本地 `cargo build/test` 与 CI 的 Rust 检查；Docker 镜像构建会在 `frontend` 阶段从 `web/` 重新构建并替换它，最终镜像只有 distroless + 一个二进制。

本地开发改了前端源码后仍需重建 `static/` 才会反映到本地二进制；Docker 构建无需手动同步。

### 改了前端之后

```bash
cd web
pnpm add <包名>         # 加依赖用这个，不要全量 pnpm install
pnpm exec tsc --noEmit  # 类型检查
pnpm exec vite build    # 产物输出到 ../static/
```

然后本地 `cargo build` 让新资产嵌入二进制；仅跑 `vite build` 不重新 `cargo build` 的话，页面不会变化。Docker 构建会自动执行前端构建，不需要手动更新 `static/`。

## 新增一个可配置项时

按顺序改这几处，避免文档与代码分叉：

1. `src/config.rs`：结构体字段 + `Default` 实现 + 需要时的 `validate()`；
2. `config.example.toml`：加键 + 中文注释（字段名必须与结构体一致）；
3. WebUI：`/tasks` 页的任务字段（`web/src/pages/TasksPage.tsx` 的 `TASK_META` / `TASK_FIELDS`）或 `/settings` 的设置页；
4. 配置文档：[`docs/configuration.md`](configuration.md) 的配置表。

## 在 VS Code 中使用

1. 安装推荐扩展（打开仓库时会提示）：`rust-analyzer`、`Even Better TOML`、`Dependi`。
2. `Ctrl+Shift+B` 运行默认构建任务（`cargo build --release`）。
3. 命令面板 → `Tasks: Run Task` 可跑 `cargo test` / `cargo clippy` / `cargo fmt` / `docker compose up`。
4. 调试：直接 F5 启动 `.vscode/launch.json` 里的「调试 bili-routine-rs」；需要复用已有密钥或加登录保护时，再按需把 `ENCRYPTION_KEY` / `WEBUI_TOKEN` 设为系统环境变量。

## AI 代理开发说明

仓库面向 AI 编码代理做了专门约定：

- [`AGENTS.md`](../AGENTS.md)：项目目标、硬性约束、技术栈、配置优先级、常用命令、规则索引、Agent 工作流与完成定义（DoD）。
- [`.agents/`](../.agents/README.md)：规则与检查表索引
  - [`.agents/rules/communication.md`](../.agents/rules/communication.md)、[`.agents/rules/rust.md`](../.agents/rules/rust.md)、[`.agents/rules/frontend.md`](../.agents/rules/frontend.md)、[`.agents/rules/testing.md`](../.agents/rules/testing.md)、[`.agents/rules/security.md`](../.agents/rules/security.md)、[`.agents/rules/bilibili-api.md`](../.agents/rules/bilibili-api.md)、[`.agents/rules/license.md`](../.agents/rules/license.md)、[`.agents/rules/comments.md`](../.agents/rules/comments.md)
  - [`.agents/prompts/implement-task.md`](../.agents/prompts/implement-task.md)
  - [`.agents/checklists/release.md`](../.agents/checklists/release.md)、[`.agents/checklists/security.md`](../.agents/checklists/security.md)

代理在开始任务前应先读 `.agents/rules/`，提交前按 `.agents/checklists/` 自查；CI 会校验 `AGENTS.md` 与 `.agents/` 结构是否完整。
