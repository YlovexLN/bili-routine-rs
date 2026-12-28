# 配置：环境变量 + config.toml

配置分两处，职责很清楚：**能用文件表达的都写 `config.toml`，只有密钥与部署差异留在环境变量。** 首次启动时若不存在 `config.toml`，程序会自动写入默认配置；Cookie 加密密钥也会自动生成在数据库同目录的 `encryption.key`。

优先级从低到高（后者覆盖前者）：

1. **内置默认值** —— 端口 `23386`、`db_path = "data/bili.db"`、时区 `Asia/Shanghai` 等；
2. **`config.toml`** —— 默认读工作目录下的 `config.toml`，可用环境变量 `CONFIG_FILE` 指定其他路径；文件不存在时自动写入默认配置并继续使用默认值；任何字段都可以省略，省略的键回落默认值；
3. **环境变量覆盖** —— 只有下面 7 项。

## 环境变量（Docker 用）

| 变量 | 必填 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `ENCRYPTION_KEY` | | 自动生成 `encryption.key` | 64 位十六进制（32 字节），用于 AEAD 加密 Cookie。**可选**：不设置时首次启动自动生成在数据库同目录（默认 `data/encryption.key`，容器内 `/data/encryption.key`）并复用；设置了则优先使用环境变量且不创建密钥文件。格式错误或密钥文件内容非法时**拒绝启动**。**不写进 `config.toml`** |
| `WEBUI_TOKEN` | | 空 | 可选的 WebUI 访问令牌。留空 = 免登录；填写 = 强制校验，至少 8 个字符。覆盖 `web.token` |
| `BIND_ADDR` | | `config.toml` 的 `web.bind` | 完整监听地址，如 `0.0.0.0:23386` |
| `PORT` | | `23386` | 只覆盖监听端口，主机名沿用 `BIND_ADDR` / `web.bind` |
| `DB_PATH` | | `config.toml` 的 `db_path` | SQLite 文件路径；容器内建议 `/data/bili.db`（默认命名卷 `bili-routine-rs-data`） |
| `TZ` | | `Asia/Shanghai` | 容器时区，同时决定 Cron 的解释时区。覆盖 `timezone` |
| `CONFIG_FILE` | | `config.toml` | 配置文件路径。容器里不必设，默认值正好是 `WORKDIR` 下的 `/data/config.toml` |

另外还有两个只影响日志、不属于业务配置的变量：`RUST_LOG`（日志级别，默认 `info`）与 `NO_COLOR`（关闭彩色输出）。

### 加密密钥文件（`encryption.key`）

- 位置：与 `db_path` 同目录的 `encryption.key`；本地默认 `data/encryption.key`，容器内 `/data/encryption.key`。Unix 下写入权限为 `0600`。
- 首次启动自动生成并持久化复用；`ENCRYPTION_KEY` 环境变量优先级更高（设置后不读不写密钥文件）。
- **删除或更换密钥会导致已保存的 Cookie 全部无法解密**，需要重新扫码登录；请与数据库一起备份整个数据目录。
- 密钥文件内容非法（非 64 位十六进制）时启动报错并给出文件路径，但不会回显文件内容。

## config.toml（主配置）

完整模板见 [`config.example.toml`](../config.example.toml)，下表是全部键的速查。字段名与 [`src/config.rs`](../src/config.rs) 的 serde 结构体一一对应，以该文件为准。

| 键 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `db_path` | string | `"data/bili.db"` | SQLite 路径，相对路径按启动时工作目录解析 |
| `timezone` | string | `"Asia/Shanghai"` | IANA 时区名，决定 Cron 与日志时间 |
| `web.bind` | string | `"0.0.0.0:23386"` | 监听地址，必须 `host:port` |
| `web.token` | string | `""` | 访问令牌，空 = 免登录；非空则至少 8 字符 |
| `web.api_enabled` | bool | `false` | 允许外部通过 Bearer / X-Webui-Token 调用 `/api/*`；开启前必须设置 `web.token`，否则启动/保存报错。关闭时仅浏览器登录会话可访问 `/api`（详见 [api.md](api.md)） |
| `mcp.enabled` | bool | `false` | 是否启用 MCP 服务（`POST /mcp`）；开启前必须设置 `web.token`，否则启动/保存报错；默认关闭 |
| `mcp.allow_run_tasks` | bool | `false` | 允许 MCP 客户端运行单个 / 全部账号的任务（`run_account`、`run_all`） |
| `mcp.allow_task_config` | bool | `false` | 允许 MCP 客户端修改任务配置（`update_task_config`） |
| `mcp.allow_account_toggle` | bool | `false` | 允许 MCP 客户端启用 / 禁用账号（`set_account_enabled`） |
| `mcp.allow_delete_account` | bool | `false` | 允许 MCP 客户端删除账号（`delete_account`，不可撤销） |
| `schedule.enabled` | bool | `true` | 是否启用定时任务 |
| `schedule.cron` | string | `"0 9 * * *"` | 5 段 Cron：分 时 日 月 星期 |
| `schedule.max_concurrency` | int | `1` | 多账号并发数，1–8；单账号内部始终串行 |
| `schedule.max_retries` | int | `0` | 账号整体失败后最多重试次数（0–3，0 = 不重试） |
| `network.delay_min_secs` | int | `3` | 任务间随机延迟下限（秒） |
| `network.delay_max_secs` | int | `10` | 随机延迟上限（秒），不得小于下限 |
| `network.base_url` | string | `"https://api.bilibili.com"` | B 站 API 地址，仅自测/代理时改 |
| `network.live_base_url` | string | `"https://api.live.bilibili.com"` | 直播接口地址 |
| `network.manga_base_url` | string | `"https://manga.bilibili.com"` | 漫画接口地址 |
| `network.passport_base_url` | string | `"https://passport.bilibili.com"` | 通行证/扫码登录接口地址 |
| `tasks.daily.enabled` | bool | `true` | 每日任务总开关 |
| `tasks.daily.login_check` | bool | `true` | 登录状态检查 |
| `tasks.daily.watch` | bool | `true` | 模拟观看 |
| `tasks.daily.share` | bool | `true` | 分享视频 |
| `tasks.daily.coin` | bool | `true` | 投币 |
| `tasks.daily.watch_duration_secs` | int | `300` | 观看总时长（秒） |
| `tasks.daily.watch_step_secs` | int | `15` | 单次上报秒数 |
| `tasks.daily.watch_max_steps` | int | `20` | 最多上报次数 |
| `tasks.daily.video_bvid` | string | `""` | 观看与分享共用的视频 BV 号（只接受 BV 号）；观看时通过 view 接口解析 aid/cid。默认留空表示每次从全站排行榜随机挑视频（观看最多 3 个不同视频，分享随机 1 个）；填写则固定使用该 BV 号。旧 `share_aid` 已废弃并被忽略 |
| `tasks.daily.coin_max_count` | int | `5` | 每日累计最多投币数（0–5，0 = 跳过；B 站每日最多 5 枚） |
| `tasks.live_medal.enabled` | bool | `true` | 点亮未点亮的粉丝牌（弹幕/点赞也受此开关控制） |
| `tasks.live_medal.danmaku` | bool | `false` | 给每个牌子对应的直播间发弹幕 |
| `tasks.live_medal.danmaku_only_when_offline` | bool | `true` | 弹幕仅在主播未开播时发送；开播时跳过并等待补发，关闭则不做开播判断 |
| `tasks.live_medal.danmaku_text` | string | `"签到"` | 弹幕内容，最多 100 字，留空用「签到」 |
| `tasks.live_medal.danmaku_count` | int | `1` | 单直播间发送弹幕条数（1–10） |
| `tasks.live_medal.like` | bool | `false` | 给每个牌子对应的直播间点赞（仅开播时执行；点赞 30 次可点亮，失败跳过） |
| `tasks.live_medal.like_count` | int | `30` | 单直播间点赞次数（1–1000，按每批最多 50 次分批上报） |
| `tasks.live_medal.whitelist_uids` | string | `""` | 主播 UID 白名单（逗号分隔；非空时仅处理白名单内主播，黑名单失效）；在 WebUI「系统设置 → 粉丝牌名单」中选择 |
| `tasks.live_medal.blacklist_uids` | string | `""` | 主播 UID 黑名单（逗号分隔；白名单为空时跳过这些主播） |
| `tasks.live_medal.skip_level` | int | `0` | 自动跳过达到该等级及以上的粉丝牌（0 = 不限制，如 21） |
| `tasks.live_medal.room_interval_ms` | int | `800` | 每个直播间请求之间的额外等待（毫秒） |
| `tasks.live_medal.retry_enabled` | bool | `true` | 未开播导致待补点时，进程内自动按间隔重跑粉丝牌任务 |
| `tasks.live_medal.retry_interval_mins` | int | `20` | 自动补点间隔（分钟，5–120） |
| `tasks.live_medal.retry_until` | string | `"23:30"` | 自动补点截止时间（HH:MM，配置时区） |
| `tasks.live_medal.extra_runs_enabled` | bool | `true` | 在额外时间点只运行粉丝牌任务 |
| `tasks.live_medal.extra_run_times` | string | `"10:00,15:00,20:00,22:00"` | 额外补跑时间点（逗号分隔，最多 12 个） |
| `tasks.vip_sign.enabled` | bool | `true` | 大会员大积分签到 |
| `tasks.vip_privilege.enabled` | bool | `true` | 大会员权益领取 |
| `tasks.manga.enabled` | bool | `true` | 漫画签到 |
| `tasks.silver2coin.enabled` | bool | `true` | 银瓜子换硬币 |
| `tasks.unfollow.enabled` | bool | `false` | 批量取关（仅手动运行） |
| `tasks.unfollow.uids` | string | `""` | 逗号分隔的 mid，留空则永不执行 |
| `tasks.charge.enabled` | bool | `false` | B 币券充电 |
| `tasks.charge.up_mid` | int | `0` | 充电对象 UP 主 mid，0 表示不执行 |
| `tasks.charge.bp_num` | int | `5` | 每次充电贝壳数，2–9999 |
| `notify.channels` | string | `""` | 推送渠道，逗号分隔，留空不推送（保存后热生效） |
| `notify.telegram_bot_token` … `notify.milky_user_id` | string | `""` | 各渠道凭据与目标（保存后热生效；token 类字段 API 响应返回 `__KEEP__` 脱敏） |

> 环境变量优先级**高于** `config.toml`。也就是说容器里设了 `PORT`，`web.bind` 的端口部分就会被它覆盖。想让 `config.toml` 说了算，就不要在 `.env` / `compose` 里设同名变量。

## 推送（运行结果通知）

支持 8 个渠道，配置后每次运行结束推送一条汇总（定时与手动都会推）。渠道名与凭据直接配置在 `config.toml` 的 `[notify]` 段，或在 WebUI 的「系统设置 → 通知」中填写保存；保存后**立即热生效**，无需重启进程。凭据在 API 响应中以 `__KEEP__` 脱敏，不会回传明文。

```toml
[notify]
# 逗号分隔，可选 telegram / wecom / dingtalk / bark / pushplus / serverchan / webhook / milky
channels = "telegram,webhook"
telegram_bot_token = ""
telegram_chat_id = ""
wecom_webhook = ""       # 企业微信群机器人地址
dingtalk_webhook = ""    # 钉钉群机器人地址
bark_url = ""            # 形如 https://api.day.app/你的key
pushplus_token = ""
serverchan_sendkey = ""  # sctp 开头会自动走 sctapi.ftqq.com
webhook_url = ""         # 自定义，POST JSON {title, body, source}
webhook_token = ""       # 可选：请求头带 Authorization: Bearer <token>，供接收端校验
milky_url = ""           # Milky 协议端地址，如 http://127.0.0.1:3000
milky_token = ""         # 可选：Milky access_token，请求头带 Authorization: Bearer
milky_group_id = ""      # 群号（与 milky_user_id 二选一）
milky_user_id = ""       # 好友 QQ 号（与 milky_group_id 二选一）
```

推送首行是项目名 `bili-routine-rs`，其后是运行类型、账号名、每步结果与错误摘要，发送前统一做脱敏；渠道地址必须是 `http(s)`，避免配置里出现 `file://` 之类的协议。

### 自定义 Webhook 与 Milky 的 token 校验

两者的 token 都是**可选**的：留空时不带认证头（兼容旧部署），填写后每个请求都附带 `Authorization: Bearer <token>`。

| 渠道 | 请求 | token 校验方 |
| --- | --- | --- |
| `webhook` | `POST <webhook_url>`，JSON `{title, body, source}` | 你自己的接收端读取该请求头 |
| `milky` | `POST <milky_url>/api/send_group_message`（群）或 `/api/send_private_message`（私聊） | Milky 协议端按自身配置的 `access_token` 校验 |

Milky 的 body 形如 `{"group_id": 123456, "message": [{"type": "text", "data": {"text": "..."}}]}`；私聊把 `group_id` 换成 `user_id`。群号与好友 QQ 号只能填一个，否则保存会报错。

协议端返回 HTTP 200 不代表成功：必须 `status == "ok"` 且 `retcode == 0`；否则该渠道记失败并带上 `retcode` 与错误消息（如 `-403 未处于登录状态`）。

## 热生效规则

在 WebUI 保存设置后立即写入 `config.toml` 并热生效，**不需要重启容器**：

- 任务开关、观看时长等参数：下一次运行就按新值执行；
- Cron / 是否启用调度：保存后立刻重载调度器；
- 推送渠道与凭据、WebUI 访问令牌、HTTP API 开关：保存后立即生效；
- 监听地址（`web.bind`）与数据库路径（`db_path`）：需要重启容器才生效。

> 也可以不用 WebUI，直接编辑 `config.toml`；默认在命名卷 `bili-routine-rs-data` 内（容器内 `/data/config.toml`），首次启动自动生成，WebUI 保存会直接写回该卷。若改用绑定挂载则是宿主机 `./data/config.toml`。直接编辑后需要重启容器（或经 WebUI 再保存一次）才热生效。
