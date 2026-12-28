<p align="center">
  <img src="web/public/icon-256.png" width="256" alt="bili-routine-rs" />
</p>

# bili-routine-rs

[![CI](https://github.com/YlovexLN/bili-routine-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/YlovexLN/bili-routine-rs/actions/workflows/ci.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/License-AGPL--3.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.75%2B-orange.svg)](https://www.rust-lang.org/)

> **非官方项目，仅用于个人学习与账号日常任务，遵守 B 站服务条款，风险自负。**
> 本项目与哔哩哔哩（bilibili）官方无关，也不提供任何“保证不被风控”的承诺。

用 Rust 写的一个极轻量的 B 站每日任务助手：单二进制、SQLite 单文件、带 WebUI、可 Docker 一键部署。

## 特性

- **扫码登录与多账号管理**：WebUI 内生成二维码，手机 App 扫码确认；Cookie 加密入库，支持启用/禁用、分组、批量导入；显示 B 站头像，加载失败回退首字母。
- **8 个可独立配置的任务**：每日任务（登录检查、模拟观看、分享、投币）、直播粉丝牌、大会员大积分签到、大会员权益领取、漫画签到、银瓜子换硬币、批量取关（默认关）、B 币券充电（默认关）。
- **先查后做**：每日任务与粉丝牌等都会先查询状态，已完成的自动跳过；投币会先查今日经验再计算数量，不会重复投币或超出每日上限与余额。
- **运行结果推送**：Telegram / 企业微信 / 钉钉 / Bark / PushPlus / Server 酱 / 自定义 Webhook / Milky；Webhook 与 Milky 均支持 `Bearer` token 校验。
- **调度与实时日志**：5 段 Cron 可配置，SSE 实时日志落库 SQLite。
- **配置即文件**：主配置是 `config/config.toml`（首次启动自动生成，模板见 [`config.example.toml`](config.example.toml)），保存即热生效；Cookie 加密密钥也自动生成在数据目录，可用环境变量覆盖。
- **单二进制**：React + Vite 前端产物编译进二进制，运行期不依赖 Node/CDN，Docker 镜像基于 distroless。
- **HTTP API 可开关**：默认关闭外部调用；开启前必须设置 `WEBUI_TOKEN`，开启后调用需令牌或登录会话（见 [docs/api.md](docs/api.md)）。
- **内置 MCP 服务**：HTTP `POST /mcp`（JSON-RPC 2.0），任意 MCP 客户端可接入；默认关闭，开启前必须设置 `WEBUI_TOKEN`，写权限按类别（运行任务、任务配置、账号启停、删除账号）单独开启，MCP 自身不能修改权限（见 [docs/mcp.md](docs/mcp.md)）。

## 任务保护摘要

- **银瓜子换硬币**：端点 `/xlive/revenue/v1/wallet/silver2coin` 与余额查询 `/xlive/revenue/v1/wallet/getStatus` 未收录于公开文档，属社区通用端点，可能随上游变更；实现上先查余额，查不到或低于 700 银瓜子直接跳过，绝不盲换。
- **B 币券充电**：未配置对象、没有可用 B 币券或上游返回余额不足时跳过，不动用真实余额。
- **批量取关**：默认关闭，只在手动运行且仅处理显式列出的 mid，留空永不执行；取关不可撤销。
- **粉丝牌**：只点亮未点亮的牌子，不送礼物、不产生消费；弹幕与点赞默认关闭。
- **大会员权益**：只领未兑换的月度权益，不自动完成需要模拟观看的前置任务。
- 详细任务清单与边界见 [docs/features.md](docs/features.md)。

## 截图

> 当前版本（浅色主题）的真实界面，1440×900 无头浏览器截取，未包含任何账号信息。

| 总览 | 登录 |
| --- | --- |
| ![总览](docs/screenshot-index.png) | ![登录](docs/screenshot-login.png) |

| 执行日志 | 系统设置 |
| --- | --- |
| ![执行日志](docs/screenshot-logs.png) | ![系统设置](docs/screenshot-settings.png) |

## 快速开始

默认端口 **23386**，WebUI 地址 <http://localhost:23386>。持久化目录固定为 `config/`（配置）与 `data/`（数据），首次启动会自动生成 `config/config.toml`、`data/encryption.key` 与 `data/bili.db`，不需要提前准备配置文件或手动生成密钥。完整步骤与注意事项见 [docs/deploy.md](docs/deploy.md)。

### 方式一：Docker Compose（推荐）

```bash
docker compose up -d
```

Linux 首次部署前先建好目录并归 65532（容器内 nonroot）：`mkdir -p config data && sudo chown -R 65532:65532 config data`。

打开 <http://localhost:23386>，在 WebUI 扫码登录 B 站账号，然后到 `/tasks` 按需配置任务。

### 方式二：docker run

```bash
docker run -d --name bili-routine-rs --restart unless-stopped \
  -p 23386:23386 -v "$PWD/config:/config" -v "$PWD/data:/data" \
  ghcr.io/ylovexln/bili-routine-rs:latest
```

需要登录保护时追加 `-e WEBUI_TOKEN=<至少 8 个字符>`；外部脚本调用 `/api/*` 还需在设置页开启 HTTP API。

### 首次启动生成的文件

- `config/config.toml`（容器内 `/config/config.toml`）：默认配置，可在 WebUI 保存（保存会覆盖本文件并热生效）。
- `data/encryption.key`（容器内 `/data/encryption.key`）：Cookie 加密密钥（32 字节随机数，Unix 权限 `0600`），**请与 `data/` 一起备份**。删除或更换它会导致已保存的 Cookie 全部无法解密，只能重新扫码登录。
- `data/bili.db`（容器内 `/data/bili.db`）：SQLite 数据库。
- 备份时把 `config/` 与 `data/` 两个目录一起打包；只备份其中一个会缺配置或解不开 Cookie。

远程访问请设置 `WEBUI_TOKEN`，并置于 Nginx/Caddy + HTTPS 之后；不要把 23386 端口直接暴露到公网。

## 文档

| 文档 | 内容 |
| --- | --- |
| [docs/deploy.md](docs/deploy.md) | Docker 部署、首次启动、Cron、备份、镜像体积、部署常见问题 |
| [docs/configuration.md](docs/configuration.md) | 环境变量、`config/config.toml` 全量配置表、推送渠道、热生效规则 |
| [docs/features.md](docs/features.md) | 功能清单与实现状态、任务保护边界 |
| [docs/usage.md](docs/usage.md) | WebUI 使用、扫码登录、粉丝牌名单、系统设置、使用常见问题 |
| [docs/api.md](docs/api.md) | HTTP API 认证、API 开关、端点表、CSRF 与 curl 示例 |
| [docs/mcp.md](docs/mcp.md) | MCP 服务：启用步骤、端点与认证、工具表、客户端配置示例 |
| [docs/security.md](docs/security.md) | Cookie 加密、密钥与令牌、公网访问建议、风控说明 |
| [docs/development.md](docs/development.md) | 本地开发、前端构建、新增配置项、VS Code、AI 代理约定 |
| [docs/README.md](docs/README.md) | 完整文档索引（含 Windows 构建与历史交接） |

## 安全提示

- **不要把 23386 端口直接暴露到公网**。远程访问请用 Nginx/Caddy 反代并启用 HTTPS，同时设置较长的 `WEBUI_TOKEN`；未配置令牌的免登录实例尤其不能暴露。
- Cookie 加密密钥默认自动生成在数据目录 `encryption.key`（也可用环境变量 `ENCRYPTION_KEY` 覆盖）；**删除或更换密钥会导致已保存的 Cookie 全部无法解密**，需要重新扫码登录，请与数据库一起备份。
- HTTP API 默认关闭；开启前必须设置 `WEBUI_TOKEN`，开启后 `/api/*` 需要令牌或登录会话验证。
- 本项目不保证不被风控，也不提供验证码/风控绕过功能；详见 [docs/security.md](docs/security.md)。

## 许可证

本项目以 **AGPL-3.0-only** 授权，全文见 [LICENSE](LICENSE)。

**本项目以 AGPL-3.0 授权。如果你修改本项目并通过网络向用户提供服务，必须依据 AGPL 第 13 条向这些用户提供修改后的源代码。**

> 第 13 条（Remote Network Interaction）要求：修改版若通过网络与用户交互，必须向这些用户免费提供一个获取“对应源码（Corresponding Source）”的途径——例如在页面页脚提供你部署版本的源码链接。部署时请把页脚中的“源码”链接替换为你自己版本的源码地址。源码中已有的版权与许可证声明不得移除。

## 免责声明

- 本项目**非官方项目**，与哔哩哔哩（bilibili）没有任何关联。
- 仅用于**个人学习**与**自己的账号日常任务**。
- 使用时请遵守 [哔哩哔哩服务条款](https://www.bilibili.com/protocol/tos) 与相关法律法规。
- 不提供任何担保；因使用本项目导致的账号风险、数据丢失或其他损失，由使用者**自行承担**。

## 致谢

- [bilibili-API-collect](https://github.com/SocialSisterYi/bilibili-API-collect)：B 站 API 的社区文档。
- [axum](https://github.com/tokio-rs/axum)、[rusqlite](https://github.com/rusqlite/rusqlite)、[React](https://react.dev/)、[Vite](https://vite.dev/)、[Tailwind CSS](https://tailwindcss.com/) 等开源项目。
