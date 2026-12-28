# .agents — AI 代理资产索引

本目录存放给 AI 编码代理（Codex / Claude Code / Cursor / Copilot 等）读的规则、提示词与自查清单。

**工作流：** 开始任务前读 `rules/` 下全部文件 → 按 `prompts/` 执行 → 提交前过 `checklists/`。
仓库级总说明在根目录 [AGENTS.md](../AGENTS.md)。

## 目录

| 路径 | 作用 | 何时读 |
| --- | --- | --- |
| [rules/rust.md](rules/rust.md) | Rust 编码规范、模块边界、依赖约束 | 写任何 `.rs` 之前 |
| [rules/frontend.md](rules/frontend.md) | 前端技术栈、设计系统、UI/UX 与响应式标准 | 改 `web/` 之前 |
| [rules/testing.md](rules/testing.md) | 测试分层、临时产物生命周期与数据隔离 | 写测试或调试脚本前 |
| [rules/security.md](rules/security.md) | 凭据处理、认证、脱敏、危险操作 | 碰 Cookie / 配置 / API 响应 / 认证时 |
| [rules/bilibili-api.md](rules/bilibili-api.md) | B 站接口使用规则、先查后做、禁止事项 | 新增或修改任务逻辑时 |
| [rules/license.md](rules/license.md) | AGPL-3.0 合规要求 | 分发或部署前 |
| [rules/comments.md](rules/comments.md) | 注释与说明文字密度上限 | 写配置模板、Dockerfile、脚本或大段注释前 |
| [rules/communication.md](rules/communication.md) | 白话需求先转专业术语与可验收规格；中文交流、术语保留英文 | 收到任何需求时 |
| [prompts/implement-task.md](prompts/implement-task.md) | 实现单个任务的提示词模板 | 开始一个具体功能 |
| [checklists/security.md](checklists/security.md) | 安全检查清单 | 提交前 |
| [checklists/release.md](checklists/release.md) | 发布检查清单 | 发版前 |

## 快速事实

**技术栈**
- 后端 Rust + Axum + rusqlite，单二进制
- 前端 React 18 + TS + Vite + Tailwind **v4** + shadcn/ui；`static/` 保留给本地 Rust 构建，Docker 镜像构建会从 `web/` 现场构建并覆盖
- 端口 `23386`，配置 `config/config.toml`（首次启动自动生成），密钥默认自动生成在 `data/encryption.key`，可用环境变量 `ENCRYPTION_KEY` 覆盖

**三个最容易踩的坑**

1. **Tailwind v4 没有 `tailwind.config.js`** —— 颜色在 `web/src/index.css` 的 `@theme inline` 里，
   新增颜色要同时写 `:root` / `.dark` 并映射 `--color-*`，否则类名静默不生成。
2. **本地改前端后必须重新 `cargo build`** —— 产物靠 `rust-embed` 编译期嵌入，只跑 `vite build` 不会生效；Docker 镜像构建会自动现场构建前端。
3. **本机构建要设 `TMP` / `TEMP`** —— 否则链接器报 `unable to make temporary file: Permission denied`。
   详见 [docs/team-build.md](../docs/team-build.md)。

**占位符约定**

文档与示例里的凭据一律用占位符，不得出现真实值：

```
ENCRYPTION_KEY=<64 位十六进制，可选；不设则自动生成 data/encryption.key>
WEBUI_TOKEN=<至少 8 字符，可选>
Cookie: SESSDATA=***; bili_jct=***; DedeUserID=***
```

## 不做什么

- 不绕过验证码、风控；不做付费任务、批量养号
- 不承诺「保证不被风控」
- 前端不虚构后端没有的能力（按钮必须真的能用）
- 不提交真实密钥、Cookie、数据库文件
