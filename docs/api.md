# HTTP API

## API 开关与认证

除 `/api/health`、`/api/version` 外，`/api/*` 是否允许外部调用由配置项 `web.api_enabled` 控制（默认 `false`，可在「系统设置 → 系统信息 → HTTP API」开关）：

| `web.token` | `web.api_enabled` | 行为 |
| --- | --- | --- |
| 未配置 | 任意 | 放行（WebUI 免登录，与以前一致；此时开关没有隔离效果） |
| 已配置 | `true` | 接受 `Authorization: Bearer <token>`、`X-Webui-Token: <token>` 或登录会话；无凭据返回 401 |
| 已配置 | `false` | 仅接受登录会话；Bearer / X-Webui-Token 返回 403 `forbidden`，提示到设置页开启 |

- **开启 API 必须已设置 `web.token`（至少 8 个字符）**：WebUI 保存时会校验，`config/config.toml` 启动时也会校验并拒绝启动。
- 关闭 API 不会影响浏览器里已登录的 WebUI 会话，因此页面本身仍可正常使用。
- `/api/logs/stream`（SSE）同样受开关与认证约束。

```bash
# 脚本调用：使用 Bearer 令牌（需要先开启 HTTP API）
curl -H "Authorization: Bearer $WEBUI_TOKEN" http://localhost:23386/api/accounts
# 也可以使用头部 X-Webui-Token: $WEBUI_TOKEN
```

## 端点列表

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/health` | 健康检查（服务状态、版本、数据库连通性），**无需认证** |
| GET | `/api/version` | 版本与许可证信息，**无需认证** |
| GET | `/api/accounts` | 账号列表（不含 Cookie） |
| POST | `/api/accounts` | 添加账号：`{"cookie": "..."}` 或 `{"qrcode_key": "..."}`（可选 `name` / `group`） |
| POST | `/api/accounts/import` | 批量导入账号（最多 50 条，逐条校验并随机延迟） |
| PATCH | `/api/accounts/:id` | 改名 / 改分组 / 改备注 / 启用禁用 / 更新 Cookie |
| DELETE | `/api/accounts/:id` | 删除账号 |
| POST | `/api/accounts/:id/run` | 手动运行单个账号；可选 `{"task": "manga"}` 只运行指定任务（取值：`daily`、`live_medal`、`vip_sign`、`vip_privilege`、`manga`、`silver2coin`、`unfollow`、`charge`；省略或 `all` 为整轮）；`id=0` 且 `{"all": true}` 运行全部启用账号 |
| GET | `/api/accounts/:id/medals` | 读取该账号已有粉丝牌对应的主播列表（UID、主播名、等级、房间号、是否点亮），用于设置页名单选择 |
| GET | `/api/login/qrcode` | 生成登录二维码（返回 SVG 与一次性 key） |
| GET | `/api/login/poll?qrcode_key=...` | 轮询扫码状态 |
| GET | `/api/logs/stream` | SSE 实时日志流 |
| GET | `/api/logs/recent?limit=100` | 最近日志 |
| GET | `/api/logs/runs?limit=50` | 最近运行记录（含触发方式、状态与耗时 `duration_ms`） |
| GET | `/api/tasks/status` | 调度状态（含 `running_tasks`：每账号正在运行的任务，`null` 表示整轮）+ 各账号今日任务完成情况 |
| GET | `/api/settings` | 读取整份配置（含 `web.api_enabled`） |
| POST | `/api/settings` | 保存整份配置（写 `config/config.toml`） |
| GET | `/api/tasks/:id` | 读取单个任务的配置 |
| POST | `/api/tasks/:id` | 只更新单个任务的配置片段（字段可省略） |

浏览器会话模式下的写请求需要额外带上 `X-CSRF-Token`（值等于 `bili_csrf` Cookie）；用 Bearer 令牌认证的请求不需要 CSRF 头。
页面路由：`/`、`/accounts`、`/tasks`、`/schedule`、`/logs`、`/settings`、`/login`，以及 `POST /auth`、`POST /logout`。

错误响应统一为 `{"ok": false, "code": "...", "error": "..."}`；API 关闭时外部令牌调用返回 HTTP 403 且 `code` 为 `forbidden`。
