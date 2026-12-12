<p align="center">
  <img src="web/public/icon-256.png" width="128" alt="bili-routine-rs" />
</p>

# bili-routine-rs（哔哩日常）

[![CI](https://github.com/OWNER/bili-routine-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/OWNER/bili-routine-rs/actions/workflows/ci.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/License-AGPL--3.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.75%2B-orange.svg)](https://www.rust-lang.org/)

> **非官方项目，仅用于个人学习与账号日常任务，遵守 B 站服务条款，风险自负。**
> 本项目与哔哩哔哩（bilibili）官方无关，也不提供任何“保证不被风控”的承诺。

用 Rust 写的一个极轻量的 B 站每日任务助手：单二进制、SQLite 单文件、带 WebUI、可 Docker 一键部署。

## 功能

- **扫码登录**：WebUI 内生成二维码，手机 App 扫码确认即可完成登录，Cookie 加密入库。
- **多账号管理**：启用/禁用、改名、删除、查看最近运行结果。
- **10 个可独立配置的任务**，每个任务在 WebUI 有专属设置页（`/tasks/<id>`），也能直接写进 `config.toml`：
  - **每日任务**（全部先查后做，已完成的自动跳过）：登录检查、模拟观看（heartbeat 分多次上报）、
    分享视频、投币（先查今日投币经验，再计算最少需要投几枚，不会重复投、不会把硬币花光）
  - **直播粉丝牌**：拉取全部粉丝勋章 → 只点亮「未点亮」的（只调用公开 Web 接口，**不送礼物、不产生任何消费**）
  - **直播签到**
  - **直播间弹幕**（默认关）
  - **大会员大积分签到**（非大会员自动跳过）
  - **大会员权益领取**（B 币券 / 漫读券等）
  - **哔哩哔哩漫画**：每日签到（先查状态，已签到跳过）
  - **银瓜子换硬币**
  - **批量取关**（默认关）
  - **B 币券充电**（默认关）
- **运行结果推送**：Telegram / 企业微信 / 钉钉 / Bark / PushPlus / Server 酱 / 自定义 Webhook，
  跑完自动推送一条汇总。
- **调度**：默认每天 09:00 执行一次，Cron 可配置（5 段，时区跟随 `timezone` / `TZ`），支持 WebUI 立即运行。
- **实时日志**：SSE 推送任务日志到页面，同时落库到 SQLite。
- **配置即文件**：主配置是 `config.toml`（含中文注释的模板见
  [`config.example.toml`](config.example.toml)），改完保存即热生效；只有密钥这类不适合进文件的东西才走环境变量。
- **轻量**：模板与静态资源编译进二进制；前端是服务端渲染 + 原生 JS + htmx（本地内联，无 CDN），
  样式/图标/动画用 Tailwind + Lucide + Motion 预生成静态文件，运行期不依赖 Node 或前端框架。

## 功能清单与实现状态

下面这张表对照了同类工具（如 BiliBiliTool）的完整任务清单，逐项说明本项目的状态，
避免“看起来支持、其实没有”的误解。

下表对齐同类工具的完整任务清单，`默认` 一列即开箱后的实际状态，`配置键` 一列是 `config.toml` 里的位置。

| 任务 | 默认 | 状态 | 配置键 | 说明 |
| --- | --- | --- | --- | --- |
| 每日任务：看视频、分享、投币 | **开** | ✅ | `[tasks.daily]` | 先查后做，不重复投币 |
| 大会员大积分：签到 | **开** | ✅ | `[tasks.vip_sign]` | 非大会员自动跳过 |
| 大会员大积分：浏览任务 | — | ⛔ | — | 需要在站内真实浏览并上报，属模拟用户行为，不做 |
| 大会员权益：每月 B 币券/优惠券 | **开** | ✅ | `[tasks.vip_privilege]` | `privilege/my` 先查 → `privilege/receive` 逐项领 |
| 漫画：签到 | **开** | ✅ | `[tasks.manga]` | 先查 `GetClockInInfo`，已签到跳过 |
| 漫画：记一次阅读 | — | ⛔ | — | 需要模拟翻页阅读，属模拟用户行为，不做 |
| 大会员漫画权益：漫读券 | **开** | ✅ | `[tasks.vip_privilege]` | 走权益接口 `type=3`（漫画福利券） |
| 银瓜子换硬币：每天一次 | **开** | ✅ | `[tasks.silver2coin]` | 先查钱包，< 700 跳过；端点未收录于公开文档，见下 |
| 直播粉丝牌：点亮 | **开** | ✅ | `[tasks.live_medal]` | 只点亮未点亮的，全部点亮 |
| 直播粉丝牌：发弹幕 | **关** | ✅ | `[tasks.live_medal]` `danmaku` | 直播间取自账号已有粉丝牌，`POST /msg/send`；被禁言/拉黑/隐藏/未开播的牌子跳过 |
| 运行结果推送（7 渠道） | 按配置 | ✅ | `[notify]` | 见「推送」一节 |
| 批量取关 | **关** | ✅ | `[tasks.unfollow]` | 仅手动运行、仅处理 `uids` 列出的 mid |
| B 币券充电 | **关** | ✅ | `[tasks.charge]` | 先查权益列表，没有可用 B 币券就跳过整项任务 |
| 直播粉丝牌：点赞 | **关** | ⚠️ | `[tasks.live_medal]` `like` | 路径 `likeReportV3` 已实测存在，但**无官方文档**（bilibili-API-collect 已关停），失败一律按跳过处理 |
| 粉丝牌：挂时长 | **关** | ⛔ | — | 需要长连接心跳刷观看时长，属刷量，未实现 |
| 天选时刻抽奖 | **关** | ⛔ | — | 抽奖接口未收录于文档，未实现 |

图例：✅ 已实现并有测试覆盖 · ⛔ 明确不做。

> 「默认关」里已实现的（批量取关、B 币券充电、直播间弹幕）在 `/tasks` 页开启后生效；
> 标记 ⛔ 的三项是**没有实现**，不是隐藏开关——`config.toml` 里也找不到对应键，避免出现“开了却没效果”的死配置。

### B 币券充电的保护

按你的要求：**任务开着，但检测到没有券就跳过这项任务**，不会动用真实余额。

执行顺序：

1. `tasks.charge.up_mid` 为 0 → 跳过（不猜对象）；
2. 查 `GET /x/vip/privilege/my`：非大会员 → 跳过；
3. 权益列表里**找不到 B 币券（type=1）或本月还没领到（state=0）** → 跳过，
   等权益任务领到后，下次运行再充；
4. 以上都满足才调 `POST /x/ugcpay/web/v2/trade/elec/pay/quick`；
5. 上游返回 `status=-4`（B 币不足）→ 记为**跳过**而非失败，且这种情况**不会产生任何扣款**。

已知局限：`privilege/my` 只反映“领没领”，不反映“这张券用没用完”。
所以真正的兜底是第 5 步——券用完后上游会返回 `-4`，不会静默扣真实余额。

### 批量取关的保护

- 默认关闭（`[tasks.unfollow] enabled = false`）；
- **只在手动点「运行」时执行**，定时任务固定跳过；
- 只处理 `tasks.unfollow.uids` 里显式列出的 mid，留空则永不执行——**不会取关全部**；
- 单次上限 200 个，每个之间插入随机延迟，单个失败不影响其余目标。

取关**不可撤销**，请先在 B 站确认名单再填。

### 关于「银瓜子换硬币」的说明

这个功能默认**开启**（`[tasks.silver2coin] enabled = true`），但端点来源需要你知道：
`/xlive/revenue/v1/wallet/silver2coin` 及其余额查询 `/xlive/revenue/v1/wallet`
**没有收录在 bilibili-API-collect 里**，属社区通用端点，可能随上游变更。

因此实现上做了两道保护：

1. 先 `GET /xlive/revenue/v1/wallet` 查银瓜子余额，**查不到就中止**，绝不盲换；
2. 余额 < 700（B 站 1 硬币 = 700 银瓜子）直接跳过，不发兑换请求。

它不消耗真实货币（银瓜子是免费获得的），但会消耗你的银瓜子余额。
若不希望执行：把 `tasks.silver2coin.enabled` 设为 `false`（或在 `/tasks/silver2coin` 页关掉）。

### 大会员权益领取的边界

- 只领 `state == 0`（未兑换）且 `type` 在 1..=7 之间的月度权益。
- `type=8`（游戏礼盒）、`type=9`（每日 10 经验）需要先完成前置任务（如看视频），
  **不自动领**——那属于模拟观看行为。
- 非大会员会直接跳过，不会反复请求。

## 推送（运行结果通知）

支持 7 个渠道，配置后每次运行结束推送一条汇总（定时与手动都会推）。

推送是本项目**唯一留在环境变量里的例外历史包袱**：渠道名与凭据目前仍从环境变量读取，
`config.toml` 里的 `[notify]` 段会被保存下来、也在设置页可见，但**不会生效**（见「已知问题」）。

```dotenv
# 逗号分隔，可选 telegram / wecom / dingtalk / bark / pushplus / serverchan / webhook
NOTIFY_CHANNELS=telegram,webhook

# 各渠道凭据（用哪个填哪个，没填的渠道会自动跳过，不会报错）
TELEGRAM_BOT_TOKEN=
TELEGRAM_CHAT_ID=
WECOM_WEBHOOK=          # 企业微信群机器人地址
DINGTALK_WEBHOOK=       # 钉钉群机器人地址
BARK_URL=               # 形如 https://api.day.app/你的key
PUSHPLUS_TOKEN=
SERVERCHAN_SENDKEY=     # sctp 开头会自动走 sctapi.ftqq.com
WEBHOOK_URL=            # 自定义，POST JSON {title, body, source}
```

使用 Docker 部署时，把这些写进 `.env` 即可（compose 文件中需要把它们传给容器）。

推送内容只包含「账号名 + 每步结果 + 错误摘要」，发送前统一做脱敏；
渠道地址必须是 `http(s)`，避免配置里出现 `file://` 之类的协议。

## 截图

> 截图占位：欢迎提交 PR 补充真实截图。

| 首页（账号 + 实时日志） | 扫码登录 |
| --- | --- |
| ![首页占位](docs/screenshot-index.png) | ![登录占位](docs/screenshot-login.png) |

| 日志页 | 设置页 |
| --- | --- |
| ![日志占位](docs/screenshot-logs.png) | ![设置占位](docs/screenshot-settings.png) |

## 快速开始（10 分钟）

默认端口 **23386**，WebUI 地址 <http://localhost:23386>。

### 1. 准备文件

```bash
mkdir -p bili-routine-rs && cd bili-routine-rs
# 把仓库里的 docker-compose.yml、Dockerfile、config.example.toml、.env.example 放到这个目录
cp config.example.toml config.toml    # 主配置：任务开关、Cron、节奏都在这里
cp .env.example .env                  # 只放密钥这几项
```

### 2. 设置加密密钥

```bash
# 32 字节十六进制密钥（用于加密 Cookie）
openssl rand -hex 32
```

编辑 `.env`，把输出填到 `ENCRYPTION_KEY`：

```dotenv
ENCRYPTION_KEY=<粘贴 openssl rand -hex 32 的输出>
TZ=Asia/Shanghai
```

> `ENCRYPTION_KEY` 只能在首次部署时生成一次并妥善保存，而且**只能**用环境变量提供
> （它不会被写进 `config.toml`，这是刻意的：密钥不进文件，避免误提交）。
> **更换密钥会导致已保存的 Cookie 全部无法解密**，需要重新扫码登录。

Windows PowerShell 生成密钥：

```powershell
[Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(32)).ToLower()
```

### 3.（可选）给 WebUI 加访问令牌

WebUI 默认**免登录**，适合本机自用。如果这台机器可能被别人访问，就设置 `WEBUI_TOKEN`：

```dotenv
WEBUI_TOKEN=<openssl rand -hex 24 的输出>
```

- 配了就**强制校验**（至少 8 个字符，否则拒绝启动），打开 WebUI 要先登录，`/api/*` 需要 Bearer 令牌；
- 不配就免登录，打开即用。

> ⚠️ 免登录时**不要把 23386 端口暴露到公网**——那等于任何人都能操作你的账号任务。
> 需要远程访问请用 Nginx/Caddy 反代 + HTTPS，并且一定要设置 `WEBUI_TOKEN`。

### 4. 启动

```bash
docker compose up -d
docker compose logs -f
```

### 5. 打开 WebUI

浏览器访问 <http://localhost:23386>。

- 没设 `WEBUI_TOKEN`：直接就是首页；
- 设了 `WEBUI_TOKEN`：会跳转到登录页，输入令牌登录；
  也可以直接访问 <http://localhost:23386/login?token=你的WEBUI_TOKEN> 一步完成登录。

### 6. 扫码登录 B 站

1. 首页点击「添加账号」或导航到「扫码登录」。
2. 点击「生成二维码」，用 B 站手机客户端扫码。
3. 手机上确认后，页面会自动保存账号并跳回首页。
4. 在首页点击该账号的「运行」，或等定时任务触发。

### 7. 按需配置任务

打开 <http://localhost:23386/tasks>，每个任务一张卡片，点进去就是它自己的设置页。
详见下面的「在 WebUI 里配置任务」。

## 在 WebUI 里配置任务

任务不再靠一堆 `ENABLE_*` 环境变量，而是集中在 `config.toml` 的 `[tasks.<id>]` 段，
WebUI 提供了图形化入口：

| 页面 | 作用 |
| --- | --- |
| `/tasks` | 任务总览：10 张卡片，显示每个任务当前是否开启，默认关闭的会标出来 |
| `/tasks/<id>` | 单个任务的设置页：开关 + 该任务专属参数（如观看时长、投币保留数、直播间号） |
| `/settings` | 全局设置：监听地址、Cron、并发数、请求延迟、时区、当前配置文件路径、推送渠道名 |

8 个任务 id（= `config.toml` 里的段名 = 页面 URL 的最后一段）：

| id | 名称 | 页面 | 默认 |
| --- | --- | --- | --- |
| `daily` | 每日任务 | `/tasks/daily` | 开 |
| `live_medal` | 直播粉丝牌（点亮 / 弹幕 / 点赞） | `/tasks/live_medal` | 开（弹幕与点赞默认关） |
| `vip_sign` | 大会员大积分签到 | `/tasks/vip_sign` | 开 |
| `vip_privilege` | 大会员权益领取 | `/tasks/vip_privilege` | 开 |
| `manga` | 漫画签到 | `/tasks/manga` | 开 |
| `silver2coin` | 银瓜子换硬币 | `/tasks/silver2coin` | 开 |
| `unfollow` | 批量取关 | `/tasks/unfollow` | **关** |
| `charge` | B 币券充电 | `/tasks/charge` | **关** |

保存后立即写入 `config.toml` 并热生效，**不需要重启容器**：

- 任务开关、观看时长等参数：下一次运行就按新值执行；
- Cron / 是否启用调度：保存后立刻重载调度器；
- 监听地址（`web.bind`）与数据库路径（`db_path`）：需要重启容器才生效。

> 也可以不用 WebUI，直接编辑 `config.toml`；容器内路径是 `/data/config.toml`，
> 对应宿主机的 `./config.toml`（挂载方式是只读的，所以请在宿主机上改，然后重启容器）。

## 扫码登录步骤（细节）

- 二维码 180 秒内有效；超时点「生成二维码」重新获取。
- 登录成功后服务端会用 `/x/web-interface/nav` 校验一次，确保 Cookie 可用后才入库。
- 同一个 B 站账号重复扫码不会产生重复记录（按 UID 去重），会更新 Cookie。
- 不方便扫码时，也可以在「扫码登录」页下方粘贴浏览器里的 `Cookie` 请求头
  （需包含 `SESSDATA`、`bili_jct`、`DedeUserID`），同样会先校验再保存。

## 配置：环境变量 + config.toml

配置分两处，职责很清楚：**能用文件表达的都写 `config.toml`，只有密钥与部署差异留在环境变量。**

优先级从低到高（后者覆盖前者）：

1. **内置默认值** —— 端口 `23386`、`db_path = "data/bili.db"`、时区 `Asia/Shanghai` 等；
2. **`config.toml`** —— 默认读工作目录下的 `config.toml`，可用环境变量 `CONFIG_FILE` 指定其他路径；
   文件不存在时全部使用默认值；任何字段都可以省略，省略的键回落默认值；
3. **环境变量覆盖** —— 只有下面 7 项。

### 环境变量（Docker 用）

| 变量 | 必填 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `ENCRYPTION_KEY` | ✅ | 无 | 64 位十六进制（32 字节），用于 AEAD 加密 Cookie。缺失或格式错误时**拒绝启动**。**只走环境变量，不写进 `config.toml`** |
| `WEBUI_TOKEN` | | 空 | 可选的 WebUI 访问令牌。留空 = 免登录；填写 = 强制校验，至少 8 个字符。覆盖 `web.token` |
| `BIND_ADDR` | | `config.toml` 的 `web.bind` | 完整监听地址，如 `0.0.0.0:23386` |
| `PORT` | | `23386` | 只覆盖监听端口，主机名沿用 `BIND_ADDR` / `web.bind` |
| `DB_PATH` | | `config.toml` 的 `db_path` | SQLite 文件路径；容器内建议 `/data/bili.db`（对应宿主 `./data`） |
| `TZ` | | `Asia/Shanghai` | 容器时区，同时决定 Cron 的解释时区。覆盖 `timezone` |
| `CONFIG_FILE` | | `config.toml` | 配置文件路径。容器里不必设，默认值正好是 `WORKDIR` 下的 `/data/config.toml` |

另外还有两个只影响日志、不属于业务配置的变量：`RUST_LOG`（日志级别，默认 `info`）与 `NO_COLOR`（关闭彩色输出）。

### config.toml（主配置）

完整模板见 [`config.example.toml`](config.example.toml)，下表是全部键的速查。
字段名与 [`src/config.rs`](src/config.rs) 的 serde 结构体一一对应，以该文件为准。

| 键 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `db_path` | string | `"data/bili.db"` | SQLite 路径，相对路径按启动时工作目录解析 |
| `timezone` | string | `"Asia/Shanghai"` | IANA 时区名，决定 Cron 与日志时间 |
| `web.bind` | string | `"0.0.0.0:23386"` | 监听地址，必须 `host:port` |
| `web.token` | string | `""` | 访问令牌，空 = 免登录；非空则至少 8 字符 |
| `schedule.enabled` | bool | `true` | 是否启用定时任务 |
| `schedule.cron` | string | `"0 9 * * *"` | 5 段 Cron：分 时 日 月 星期 |
| `schedule.max_concurrency` | int | `1` | 多账号并发数，1–8；单账号内部始终串行 |
| `network.delay_min_secs` | int | `3` | 任务间随机延迟下限（秒） |
| `network.delay_max_secs` | int | `10` | 随机延迟上限（秒），不得小于下限 |
| `network.base_url` | string | `"https://api.bilibili.com"` | B 站 API 地址，仅自测/代理时改 |
| `network.live_base_url` | string | `"https://api.live.bilibili.com"` | 直播接口地址 |
| `network.manga_base_url` | string | `"https://manga.bilibili.com"` | 漫画接口地址 |
| `tasks.daily.enabled` | bool | `true` | 每日任务总开关 |
| `tasks.daily.login_check` | bool | `true` | 登录状态检查 |
| `tasks.daily.watch` | bool | `true` | 模拟观看 |
| `tasks.daily.share` | bool | `true` | 分享视频 |
| `tasks.daily.coin` | bool | `true` | 投币 |
| `tasks.daily.watch_duration_secs` | int | `300` | 观看总时长（秒） |
| `tasks.daily.watch_step_secs` | int | `15` | 单次上报秒数 |
| `tasks.daily.watch_max_steps` | int | `20` | 最多上报次数 |
| `tasks.daily.share_aid` | int | `1705676063` | 分享/观看使用的视频 av 号 |
| `tasks.daily.coin_keep_count` | int | `1` | 投币后至少保留的硬币数（0 = 不保留） |
| `tasks.live_medal.enabled` | bool | `true` | 点亮未点亮的粉丝牌（弹幕/点赞也受此开关控制） |
| `tasks.live_medal.danmaku` | bool | `false` | 给每个牌子对应的直播间发弹幕 |
| `tasks.live_medal.danmaku_text` | string | `"签到"` | 弹幕内容，最多 100 字，留空用「签到」 |
| `tasks.live_medal.like` | bool | `false` | 给每个牌子对应的直播间点赞（无官方文档，失败跳过） |
| `tasks.live_medal.room_interval_ms` | int | `800` | 每个直播间请求之间的额外等待（毫秒） |
| `tasks.vip_sign.enabled` | bool | `true` | 大会员大积分签到 |
| `tasks.vip_privilege.enabled` | bool | `true` | 大会员权益领取 |
| `tasks.vip_privilege.max_claim` | int | `0` | 单次最多领几项，0 = 全部 |
| `tasks.manga.enabled` | bool | `true` | 漫画签到 |
| `tasks.silver2coin.enabled` | bool | `true` | 银瓜子换硬币 |
| `tasks.unfollow.enabled` | bool | `false` | 批量取关（仅手动运行） |
| `tasks.unfollow.uids` | string | `""` | 逗号分隔的 mid，留空则永不执行 |
| `tasks.charge.enabled` | bool | `false` | B 币券充电 |
| `tasks.charge.up_mid` | int | `0` | 充电对象 UP 主 mid，0 表示不执行 |
| `tasks.charge.bp_num` | int | `5` | 每次充电贝壳数，2–9999 |
| `notify.channels` | string | `""` | 推送渠道，逗号分隔，留空不推送（⚠️ 当前不生效，见「已知问题」） |
| `notify.telegram_bot_token` … `notify.webhook_url` | string | `""` | 各渠道凭据（⚠️ 同上，当前不生效） |

> 环境变量优先级**高于** `config.toml`。也就是说容器里设了 `PORT`，`web.bind` 的端口部分就会被它覆盖。
> 想让 `config.toml` 说了算，就不要在 `.env` / `compose` 里设同名变量。

## 已知问题（文档与代码的一致性）

迁移到 `config.toml` 的过程中，以下几处代码还没有跟上，先在这里如实说明，避免踩坑：

1. **推送配置不读 `config.toml`。** `[notify]` 段能被保存、能在设置页看到，但实际推送走的是
   环境变量 `NOTIFY_CHANNELS` 及各渠道凭据（`Notifier::from_env()`）。配置了 `[notify]` 却收不到推送时，
   请改用环境变量。
2. **`CONFIG_FILE` 覆盖对 `Settings::load()` 有效，但对 WebUI 保存无效。**
   `Settings::save()` 直接写死默认的 `config.toml`。用 `CONFIG_FILE` 指向别的路径时，
   启动会读那个文件，但在 WebUI 里保存会写回工作目录下的 `config.toml`，两边就分叉了。
   容器部署不受影响（默认路径正好是 `/data/config.toml`）。
3. **`CONFIG_FILE` 在 `apply_env_overrides()` 里只是一句空操作**（读出来又丢掉）。
   真正决定路径的是 `config_path()`，结果是一样的，只是这段代码容易误读。
4. **`config.toml` 里的 `db_path` 不参与容器部署。** compose 用 `DB_PATH=/data/bili.db` 覆盖它，
   因为容器的工作目录是 `/data`，相对路径会落到数据卷里，不如显式写绝对路径清晰。

## Cron 配置

- 使用 5 段表达式：`分 时 日 月 星期`，例如：
  - `0 9 * * *` 每天 09:00
  - `30 7 * * 1-5` 工作日 07:30
  - `*/30 * * * *` 每 30 分钟（**不建议**，会频繁请求）
- 写 `config.toml` 的 `schedule.cron`，或在 WebUI「设置」页修改并保存；
  保存后立即重载调度器，无需重启。
- 时区由 `timezone`（容器内通常被 `TZ` 覆盖）决定（`chrono-tz` 编译期时区数据），改时区需要重启容器。
- `schedule.max_concurrency` 也走重启才完全生效。

## 数据与备份

- 所有数据都在 `./data/bili.db`（SQLite，WAL 模式），复制该文件即完成备份。
- 数据库有 4 张表：`accounts`、`task_logs`、`runs`、`settings`。
  其中 `settings` 表是历史遗留，配置已经全部搬到 `config.toml`，程序不再读写它。
- `accounts.cookie_encrypted` 是 AEAD 密文；**没有 `ENCRYPTION_KEY` 无法恢复**，请与数据库分开备份密钥。
- 配置文件（`config.toml`）也要一起备份；它和数据库是配套的，缺一个都跑不起来。

## HTTP API

所有 `/api/*`（除 `/api/health`、`/api/version`）都需要认证（配置了 `WEBUI_TOKEN` 时）：

```bash
# 脚本调用：使用 Bearer 令牌
curl -H "Authorization: Bearer $WEBUI_TOKEN" http://localhost:23386/api/accounts
# 也可以使用头部 X-Webui-Token: $WEBUI_TOKEN
```

未配置 `WEBUI_TOKEN` 时，这些接口不校验凭据，直接可调。

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/health` | 健康检查（服务状态、版本、数据库连通性），**无需认证** |
| GET | `/api/version` | 版本与许可证信息，**无需认证** |
| GET | `/api/accounts` | 账号列表（不含 Cookie） |
| POST | `/api/accounts` | 添加账号：`{"cookie": "..."}` 或 `{"qrcode_key": "..."}` |
| PATCH | `/api/accounts/:id` | 改名 / 启用禁用 / 更新 Cookie |
| DELETE | `/api/accounts/:id` | 删除账号 |
| POST | `/api/accounts/:id/run` | 手动运行单个账号；`id=0` 且 `{"all": true}` 运行全部启用账号 |
| GET | `/api/login/qrcode` | 生成登录二维码（返回 SVG 与一次性 key） |
| GET | `/api/login/poll?qrcode_key=...` | 轮询扫码状态 |
| GET | `/api/logs/stream` | SSE 实时日志流 |
| GET | `/api/logs/recent?limit=100` | 最近日志 |
| GET | `/api/tasks/status` | 调度状态 + 各账号今日任务完成情况 |
| GET | `/api/settings` | 读取整份配置 |
| POST | `/api/settings` | 保存整份配置（写 `config.toml`） |
| GET | `/api/tasks/:id` | 读取单个任务的配置 |
| POST | `/api/tasks/:id` | 只更新单个任务的配置片段（字段可省略） |

浏览器会话模式下的写请求需要额外带上 `X-CSRF-Token`（值等于 `bili_csrf` Cookie）；
用 Bearer 令牌认证的请求不需要 CSRF 头。
页面类接口：`/`、`/tasks`、`/tasks/:id`、`/logs`、`/settings`、`/login`、`POST /auth`、`POST /logout`。

## 安全说明

- Cookie 使用 ChaCha20-Poly1305（AEAD）加密后写入 SQLite，密文格式带版本号与 AAD。
- `ENCRYPTION_KEY` 必须是 64 位十六进制；缺失时代码会打印中文错误并退出（退出码 2）。
- 日志中不输出 Cookie、`bili_jct`、`SESSDATA`、密钥；所有日志文本还会再经过一次脱敏兜底。
- 配置了 `WEBUI_TOKEN` 时管理接口必须认证；页面未登录会跳转 `/login`。
  未配置时 WebUI 免登录——**只适合本机或可信内网**。
- 静态资源路径做了白名单校验，防止路径穿越。
- **不要把 23386 端口直接暴露到公网**。如需远程访问，请用 Nginx/Caddy 反代并启用 HTTPS，
  同时设置较长的 `WEBUI_TOKEN`。
- 容器以非 root（distroless 的 `nonroot`，uid 65532）运行，丢弃全部 capabilities，根文件系统只读。
- `config.toml` 里可能含推送凭据，**不要提交到任何仓库**；
  `ENCRYPTION_KEY` 与 `WEBUI_TOKEN` 只放 `.env` 或系统环境变量。

## 关于风控

本项目：
- 只调用公开的 Web 接口，内置随机延迟、合理的 User-Agent 与请求间隔，全部可配置；
- 每次动作前先查询状态，已完成的不会重复执行；
- **不保证**不被风控、不保证一定拿满经验，也不提供验证码/风控绕过功能。

如果你的账号触发了风控，请增大 `network.delay_min_secs` / `network.delay_max_secs`，
并把 `schedule.max_concurrency` 设为 1。

## 镜像与体积

- 多阶段构建：`cargo-chef` 预编译依赖 → 运行镜像基于 `gcr.io/distroless/cc-debian12:nonroot`。
- 运行镜像只包含二进制（+ distroless 自带的 CA 证书与 glibc），以 uid 65532 非 root 运行。
- 时区数据由 `chrono-tz` 编译期嵌入，运行期不依赖 `/usr/share/zoneinfo`；
  模板与静态资源由 `askama` / `rust-embed` 嵌入二进制，运行期不读盘。
- 镜像里没有 `curl`/`wget`，健康检查用二进制自身：`bili-routine-rs --healthcheck`（成功返回 0）。
- 容器工作目录是 `/data`，也就是 `config.toml` 的查找位置（compose 把 `./config.toml` 只读挂到这里）。
- 实测（本仓库一次 release 构建）：二进制约 **7.8 MB**；进程空闲 RSS 约 **9 MB**（`WorkingSet`）。
- 容器里可用 `docker stats bili-routine-rs` 观察内存。

## 开发

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cp config.example.toml config.toml      # 可选：不复制则全部用内置默认值
export ENCRYPTION_KEY=$(openssl rand -hex 32)   # 必填，且只走环境变量
cargo run                                        # 默认监听 0.0.0.0:23386
```

目录结构与编码规范见 [`AGENTS.md`](AGENTS.md)。

- 集成测试使用**本地 mock** 的 B 站服务端（`tests/support.rs`），不会访问真实接口。
- 单元测试在各自模块内（`#[cfg(test)] mod tests`）与 `src/selftests/`。
- 前端第三方文件：`static/vendor/htmx.min.js`（htmx 1.9.12，BSD-2-Clause）。
- 测试与构建脚本都不需要联网（依赖已固定，见 `Cargo.lock`）。
- `.vscode/` 里已备好 rust-analyzer 设置、构建/测试/运行任务与调试配置；
  调试用的 `ENCRYPTION_KEY` / `WEBUI_TOKEN` 从**你自己的环境变量**读取，不会写进仓库。
- 在本机（Windows）构建与测试前，先按 [`docs/team-build.md`](docs/team-build.md) 设置
  本地工具链环境变量（`.tools/` 缓存、`rustup run stable-gnu`、`--offline`）。
- 本地自检 Agent 资产（等价于 CI 的 `agent-assets` 任务）：

  ```powershell
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-agent-assets.ps1
  ```

### 前端开发

WebUI 是**服务端渲染**的：Askama 渲染 HTML，浏览器只加载原生 JS + htmx。
样式与图标在开发期用 Node 工具链生成，但**构建 Rust 二进制时不需要 Node**。

| 用途 | 工具 | 产物 | 说明 |
| --- | --- | --- | --- |
| 样式 | Tailwind CSS 3.4 | `static/app.css` | 按模板里出现的类名裁剪 |
| 图标 | Lucide（`lucide-static`） | `src/templates/icons.html` | 生成的 SVG 精灵表 |
| 动画 | Motion（`@motionone/dom`） | `static/vendor/motion.min.js` | 暴露 `window.biliMotion`，尊重「减少动态效果」偏好 |

前端工程在 [`web/`](web)，用 pnpm 管理。**没有** React / Vue / Vite / WASM，
仍然满足仓库「不引入重型前端框架」的约束——上面三个依赖只用来生成静态文件，
运行期浏览器里既没有框架也没有构建产物之外的运行时。

#### 为什么产物要提交

`static/app.css`、`static/vendor/motion.min.js`、`src/templates/icons.html` 是生成物，
但**必须提交进 git**：

- 项目主打「单二进制、`cargo build` 不依赖 Node」；`rust-embed` / `askama` 直接把这些文件
  编进二进制。Docker 镜像因此只有 distroless + 一个二进制（见上面「镜像与体积」）。
- 如果改成构建时现场生成，Dockerfile 就得引入 Node 阶段跑 `pnpm install`，
  镜像会从约 10 MB 涨到几百 MB，违背轻量约束。

代价是：**改了模板或样式后必须手动重建产物**，否则线上缺样式（Tailwind 是裁剪式生成，
模板里新增的类名不会自己出现）。CI 的 `frontend` 任务会重跑构建并用 `git diff` 校验，
产物不同步会直接失败。

#### 改了样式或模板之后

```bash
cd web
pnpm install          # 首次或依赖变动时
pnpm run build        # = tailwindcss 编译 app.css + 生成图标 + esbuild 打包 motion
```

然后把重新生成的 `static/app.css`、`static/vendor/motion.min.js`、
`src/templates/icons.html` 与源码**一起提交**。

- 涉及哪些文件：模板改 `src/templates/*.html`；`static/app.js`（页面脚本）是手写文件，
  不属于 `pnpm run build` 的产物，但其里用到的 Tailwind 类名也参与裁剪；
  颜色/字体/断点改 `web/tailwind.config.mjs`；
  组件级样式（`.field`、`.logbox`、`.qr-box`、`.toast` 等）改 `web/src/input.css`；
  动画封装改 `web/src/motion.ts`。
- `tailwind.config.mjs` 扫描的是 `../src/templates/**/*.html` 与 `../static/**/*.js`，
  所以在 `.js` 里动态拼出的类名（如 `classList.toggle('opacity-70', ...)`）同样会被收进 CSS。
- esbuild 的 postinstall（下载平台二进制）由 `web/pnpm-workspace.yaml` 的
  `allowBuilds.esbuild` 与 `onlyBuiltDependencies` 放行，这两项已提交；本机 pnpm 11.9.0
  实测 `pnpm run build` 可正常完成。如果换用其它 pnpm 版本后出现
  `ERR_PNPM_IGNORED_BUILDS: Ignored build scripts: esbuild`，执行一次 `pnpm approve-builds`
  放行 esbuild 即可。
- `web/node_modules/` 已被 `.gitignore` 与 `.dockerignore` 排除，不会进仓库也不会进镜像。

#### 加一个图标

1. 在 `web/scripts/build-icons.mjs` 的 `ICONS` 数组里加上 lucide 图标名（如 `'trash-2'`，
   名字取自 [lucide.dev](https://lucide.dev/icons/)）；
2. 重新 `pnpm run build`，它会生成 `src/templates/icons.html`（**勿手改**，文件头有注释）；
3. 模板里这样用（`base.html` 已 `{% include "icons.html" %}`）：

   ```html
   <svg class="icon"><use href="#i-trash-2"/></svg>
   ```

   `.icon` 控制基线尺寸（`h-4 w-4`），需要更大时叠加 Tailwind 尺寸类，
   如 `<svg class="icon h-5 w-5 text-brand-400">`。图标数量以 `ICONS` 数组为准。

### 新增一个可配置项时

按顺序改这几处，避免文档与代码分叉：

1. `src/config.rs`：结构体字段 + `Default` 实现 + 需要时的 `validate()`；
2. `config.example.toml`：加键 + 中文注释（字段名必须与结构体一致）；
3. WebUI：`/tasks/<id>` 的任务页字段（`web/pages.rs`）或 `/settings` 的设置页；
4. 本文档的配置表。

## 在 VS Code 中使用

1. 安装推荐扩展（打开仓库时会提示）：`rust-analyzer`、`Even Better TOML`、`Dependi`。
2. `Ctrl+Shift+B` 运行默认构建任务（`cargo build --release`）。
3. 命令面板 → `Tasks: Run Task` 可跑 `cargo test` / `cargo clippy` / `cargo fmt` /
   `docker compose up (build)` / 资产自检。
4. 调试：先把 `ENCRYPTION_KEY`（以及可选的 `WEBUI_TOKEN`）设为系统环境变量，然后 F5 启动
   `.vscode/launch.json` 里的「调试 bili-routine-rs」。

## 常见问题

**Q：启动后容器一直重启？**
A：先看 `docker compose logs -f`。最常见原因是没设置 `ENCRYPTION_KEY`，或者 `config.toml` 格式写错了
（日志会明确提示是哪个文件的哪一行）。

**Q：打开 23386 端口打不开页面？**
A：依次检查：容器是否在跑（`docker compose ps`）、端口是否被占用、`config.toml` 的 `web.bind`
与 `.env` 的 `PORT` 是否一致、compose 的 `ports` 两端是否对得上。

**Q：我改了 `config.toml`，为什么没生效？**
A：在宿主机改完需要重启容器（文件是只读挂载进去的）；在 WebUI 里改则立即生效，无需重启。

**Q：忘记 WebUI 令牌怎么办？**
A：修改 `.env` 里的 `WEBUI_TOKEN` 后 `docker compose up -d` 重建容器即可，不影响已保存的账号。
也可以直接删掉该行（留空）暂时走免登录。

**Q：WebUI 完全不要求登录，正常吗？**
A：正常。`WEBUI_TOKEN` 现在是可选的，没配置就免登录，适合本机自用。要在外网访问就一定要配。

**Q：账号显示 `relogin`？**
A：B 站登录态失效，去「扫码登录」重新扫一次即可，会覆盖旧 Cookie 而不会产生重复账号。

**Q：粉丝牌日常具体做了什么？会花我的钱吗？**
A：只做两件事，都不花钱：(1) 用 `GetMyMedals` 拉出你所有粉丝勋章，**只点亮「未点亮」**的那些
（`fansMedal/wear`），已点亮或今日亲密度已满的跳过；(2) 直播签到（先查 `WebGetSignInfo`，
已签到/活动已下线都会自动跳过）。**不送任何礼物**——包括免费礼物，因为送礼涉及真实消费和余额
校验，本项目不做。想看亲密度增长，请手动在直播间看播或送礼。

**Q：投币数量为什么不是固定 5 枚？**
A：程序先查今日投币经验（每枚 10 经验、每日上限 50），再计算还差几枚，并受硬币余额与
`tasks.daily.coin_keep_count` 约束，避免重复投币和把硬币花光。

**Q：改了 `ENCRYPTION_KEY` 后所有账号失效？**
A：密钥用于解密 Cookie，换密钥等于丢失旧密文。请把密钥和数据库一起备份。

**Q：可以多开吗？**
A：同一份数据库（`./data`）只能被一个容器实例挂载，请勿对同一目录启动多个实例。

## AI 代理开发说明

仓库面向 AI 编码代理做了专门约定：

- [`AGENTS.md`](AGENTS.md)：项目目标、硬性约束、技术栈、配置优先级、常用命令、编码规范、Agent 工作流与完成定义（DoD）。
- [`.agents/`](.agents/README.md)：规则与检查表索引
  - [`.agents/rules/rust.md`](.agents/rules/rust.md)、[`.agents/rules/security.md`](.agents/rules/security.md)、
    [`.agents/rules/bilibili-api.md`](.agents/rules/bilibili-api.md)、[`.agents/rules/license.md`](.agents/rules/license.md)
  - [`.agents/prompts/implement-task.md`](.agents/prompts/implement-task.md)
  - [`.agents/checklists/release.md`](.agents/checklists/release.md)、[`.agents/checklists/security.md`](.agents/checklists/security.md)

代理在开始任务前应先读 `.agents/rules/`，提交前按 `.agents/checklists/` 自查；
CI 会校验 `AGENTS.md` 与 `.agents/` 结构是否完整。

## 许可证

本项目以 **AGPL-3.0-only** 授权，全文见 [LICENSE](LICENSE)。

**本项目以 AGPL-3.0 授权。如果你修改本项目并通过网络向用户提供服务，必须依据 AGPL 第 13 条向这些用户提供修改后的源代码。**

> 第 13 条（Remote Network Interaction）要求：修改版若通过网络与用户交互，
> 必须向这些用户免费提供一个获取“对应源码（Corresponding Source）”的途径
> ——例如在页面页脚提供你部署版本的源码链接。
> 部署时请把页脚中的“源码”链接替换为你自己版本的源码地址。
> 源码中已有的版权与许可证声明不得移除。

## 免责声明

- 本项目**非官方项目**，与哔哩哔哩（bilibili）没有任何关联。
- 仅用于**个人学习**与**自己的账号日常任务**。
- 使用时请遵守 [哔哩哔哩服务条款](https://www.bilibili.com/protocol/tos) 与相关法律法规。
- 不提供任何担保；因使用本项目导致的账号风险、数据丢失或其他损失，由使用者**自行承担**。

## 致谢

- [bilibili-API-collect](https://github.com/SocialSisterYi/bilibili-API-collect)：B 站 API 的社区文档。
- [axum](https://github.com/tokio-rs/axum)、[askama](https://github.com/djc/askama)、[rusqlite](https://github.com/rusqlite/rusqlite)、[htmx](https://htmx.org/) 等开源项目。
