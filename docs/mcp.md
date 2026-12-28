# MCP 服务

本项目内置一个纯 Rust 实现的 MCP（Model Context Protocol）服务，端点为 `POST /mcp`，
使用 JSON-RPC 2.0（Streamable HTTP，无状态），任意 MCP 客户端（Claude Desktop、Cursor、DSH 等）
都可以通过 HTTP 调用本实例的工具。

## 启用步骤

1. 设置 `WEBUI_TOKEN`（至少 8 个字符），例如在 `.env` 或容器环境变量中配置；
2. 打开 WebUI 的「系统设置 → MCP」，确认「启用 MCP 服务」已打开；
3. 需要写操作时再打开「允许写操作」（默认关闭，只提供只读工具）；
4. 在 MCP 客户端中配置端点 `http://<host>:23386/mcp` 与请求头
   `Authorization: Bearer <WEBUI_TOKEN>`。

> 未配置 `WEBUI_TOKEN` 时 `/mcp` 返回 403；令牌错误或缺失返回 401。
> 配置修改后立即生效，无需重启进程。

## 端点与认证

| 项 | 说明 |
| --- | --- |
| 地址 | `POST /mcp` |
| 认证 | `Authorization: Bearer <WEBUI_TOKEN>` 或 `X-Webui-Token: <WEBUI_TOKEN>` |
| 协议 | JSON-RPC 2.0，支持单条与批量消息 |
| 方法 | `initialize`、`notifications/initialized`、`ping`、`tools/list`、`tools/call` |
| 其它 HTTP 方法 | `GET /mcp` 返回 405；`DELETE /mcp` 返回 204 |

`initialize` 返回的协议版本为 `2025-06-18`；客户端请求 `2024-11-05` / `2025-03-26` / `2025-06-18` 时按其请求的版本回显。

## 工具

### 只读（始终提供）

| 工具 | 说明 |
| --- | --- |
| `health` | 实例健康状态、版本、数据库与调度状态 |
| `list_accounts` | 账号列表（不含 Cookie）：启用状态、分组与最近运行结果 |
| `get_account_medals` | 某账号已有粉丝牌对应的主播列表（等级、房间号、是否点亮） |
| `get_task_status` | 调度状态与每个账号今日任务完成情况 |
| `recent_logs` | 最近的执行日志（已脱敏），`limit` 默认 100、最大 500 |
| `recent_runs` | 最近的运行记录（触发方式、状态、耗时与摘要），`limit` 默认 50、最大 100 |
| `get_settings` | 配置（凭据与令牌已脱敏为占位符） |
| `get_task_config` | 单个任务的配置 |

### 写操作（仅 `mcp.allow_write = true` 时提供）

| 工具 | 说明 |
| --- | --- |
| `run_account` | 手动运行单个账号；可选 `task` 只运行指定任务 |
| `run_all` | 立即运行全部启用账号 |
| `set_account_enabled` | 启用或禁用账号 |
| `update_task_config` | 局部更新单个任务的配置（只覆盖传入字段） |
| `delete_account` | 删除账号及其加密凭据与执行记录，不可撤销 |

只读模式下写工具不会出现在 `tools/list` 中，直接调用也会返回 `isError: true` 的错误。

## 权限边界

- MCP 工具**不能**修改 `[mcp]` 开关、`web.token`、`web.bind` 等配置，权限只能在 WebUI 或 `config.toml` 中修改；
- 任何工具都不返回 Cookie、`ENCRYPTION_KEY`、`WEBUI_TOKEN` 等凭据；
- `get_settings` 返回的配置中凭据与令牌均为 `__KEEP__` 占位符；
- 错误信息经过脱敏，不会回显敏感值。

## 客户端配置示例

```json
{
  "mcpServers": {
    "bili-routine-rs": {
      "url": "http://127.0.0.1:23386/mcp",
      "headers": {
        "Authorization": "Bearer <WEBUI_TOKEN>"
      }
    }
  }
}
```

不同客户端的字段名略有差异，按客户端文档填写 `url` 与请求头即可。

## 错误码

| 情况 | 返回 |
| --- | --- |
| 未配置 `WEBUI_TOKEN` | HTTP 403 |
| `[mcp] enabled = false` | HTTP 403 |
| 缺少或错误的令牌 | HTTP 401 |
| 请求体不是合法 JSON | JSON-RPC 错误 `-32700` |
| 未知方法 | JSON-RPC 错误 `-32601` |
| 工具执行失败 | 结果中 `isError: true` 与文本说明 |

## 安全提示

- MCP 与 HTTP API 一样需要令牌；不要把未加密的 `23386` 端口直接暴露到公网，建议置于 Nginx/Caddy + HTTPS 之后；
- 默认只读；确认需要后再开启写操作；
- 如需临时关闭 MCP，在「系统设置 → MCP」关闭「启用 MCP 服务」即可。
