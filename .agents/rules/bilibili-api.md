# B 站 API 规则

参考：<https://github.com/SocialSisterYi/bilibili-API-collect>（公开的社区文档）
本项目只使用文档中列出的**官方 Web 接口**，不实现绕过验证码、风控、付费任务或批量养号。

## 1. 执行顺序（先查后做）

单账号一次运行的固定顺序，任何新增任务都必须插在“查询”之后：

```
1. GET  /x/web-interface/nav                 登录态 + 硬币余额（money）
2. GET  /x/member/web/exp/reward             每日任务进度（watch / share / coins）
3. GET  /x/web-interface/ranking/v2           未配置固定视频时，排行榜随机取观看视频（最多 3 个）
   GET  /x/web-interface/view                 按 BV 号取 aid / cid / 时长
   GET  /x/click-interface/web/heartbeat      观看上报 × N（仅当 reward.watch == false）
4. POST /x/web-interface/share/add             分享（仅当 reward.share == false；未配置固定视频时先 ranking 随机挑 1 个 BV）
5. GET  /x/web-interface/coin/today/exp      今日投币经验
6. GET  /x/web-interface/ranking/v2           排行榜取不同视频（投币前）
   POST /x/web-interface/coin/add            投币（每视频最多 2 枚，数量由第 5 步推算）
7. GET  /xlive/app-ucenter/v1/user/GetMyMedals   粉丝勋章（直播域，先查）
8. POST /xlive/web-room/v1/fansMedal/wear        点亮未点亮的勋章
9. GET  /xlive/web-ucenter/v1/sign/WebGetSignInfo 直播签到状态
10. GET /xlive/web-ucenter/v1/sign/DoSign         直播签到（已下线则视为跳过）
11. GET  /x/vip/vip_center/sign_in/three_days_sign 大会员大积分签到状态（先查）
    POST /pgc/activity/score/task/sign2           未签到才签到（非大会员/已签到跳过）
12. POST manga/…/GetClockInInfo                   漫画签到状态（漫画域）
13. POST manga/…/ClockIn                          漫画签到
14. GET  /x/vip/privilege/my                      大会员权益状态（先查）
15. POST /x/vip/privilege/receive                 领取单项权益（type 1..7）
16. GET  /xlive/revenue/v1/wallet                 直播钱包余额（银瓜子换硬币的前置校验）
17. POST /xlive/revenue/v1/wallet/silver2coin     银瓜子换硬币（默认关闭）
```

运行前检查：第 2 步之后、执行观看/分享/投币之前，若 `nav.level_info.current_level >= 6`（账号满级 Lv6）
或 `reward.exp >= 65`（登录 5 + 观看 5 + 分享 5 + 投币 50 的每日上限已满），则三项均记 `Skipped`
且不请求 view / heartbeat / share / coin 接口；`login_check` 仍作为认证前置执行。

直播接口在 `api.live.bilibili.com`，由 `BiliClient::live_base_url` 单独配置；
测试里通过 `with_live_base_url(mock_base)` 全部指向本地 mock，**绝不出网**。

规则：

- 第 1 步失败（`code` 为 `-101` / `-111`）→ 账号标记 `relogin`，**不再发任何动作请求**。
- 第 2 步显示已完成的任务必须跳过，并记 `skipped` 日志。
- 不允许“为了保险再投一次”：任何动作前都必须有对应的查询。

## 2. 投币数量计算

- `coin/today/exp` 返回今日已获投币经验（每投 1 枚 +10，上限 50）。
- 需要投的枚数 = `ceil((50 - exp) / 10)`；今日已投枚数 = `floor(exp / 10)`。
- 用户每日上限 `COIN_MAX_COUNT`（0–5，默认 5）要扣掉今日已投：`剩余上限 = max(0, COIN_MAX_COUNT - floor(exp / 10))`。
- 余额约束：`可用 = max(0, floor(money))`，余额不足时按可用枚数投；不再提供单独的保留硬币选项——每日最多投币数已经限制总量。
  实际投 `min(需要, 剩余上限, 可用)`。`COIN_MAX_COUNT` 是累计上限，不是必须投满的目标。
- 单个视频最多投 2 枚（`multiply` 上限 2），每日 5 枚必须用多个视频分 2+2+1 批完成；禁止对固定 `av170001` 一次投 5 枚。
- 投币前从 `/x/web-interface/ranking/v2?rid=0&type=all` 取排行榜视频并随机打乱，每个批次换不同 aid；请求带视频页 Referer 与网页端常见参数（`eab_x/ramval/source/ga`）。
- `reward.coins >= 50` 视为任务已完成，直接跳过。
- 返回 `34005`（当前视频已达投币上限）→ 跳过该视频换下一个；可重查 `coin/today/exp`，只有经验已满或达到用户每日上限时才结束。`86002` 作为兼容分支，表示该视频已投过，同样换下一个，不把整项任务判成已完成。
- 必须有边界测试，见 `src/tasks/coin.rs`。

## 3. 随机延迟与节奏

- 每个任务之间插入 `rand(min..=max)` 毫秒延迟，默认 3000–10000，由 `config/config.toml` 的
  `[network] delay_min_secs` / `delay_max_secs` 配置（设置页可改，保存后热生效）。
- 观看上报之间使用单步时长的 0.5–1.2 倍随机间隔。
- 投币分批之间 0.8–2 秒随机间隔。
- **不做**任何“保证不被风控”的承诺；README 与页面文案都必须说明这一点。

## 4. CSRF

- CSRF 值只从 Cookie 中的 `bili_jct` 读取，通过表单字段 `csrf` 提交。
- 禁止打印、禁止写日志、禁止返回给前端。
- 缺少 `bili_jct` 时视为凭据不完整，要求重新登录。

## 5. 请求形态

- 统一 `User-Agent`（桌面 Chrome）、`Referer: https://www.bilibili.com/`、`Origin`、`Accept`。
- 需要 `w_rid`/`wts` 的接口使用 `src/bilibili/sign.rs` 的 `sign()`（WBI 签名）。
- `dm_*` 指纹参数每次请求重新随机（`fingerprint_params()`），只为让请求形态一致。
- 浏览器设备指纹 `buvid3`/`buvid4` 必须来自 `GET /x/frontend/finger/spi`（`b_3`/`b_4`）；扫码登录通常不返回这两项，代码在登录/创建账号/任务运行时检测缺失或旧版伪造形态并自动刷新、加密写回。禁止再随机拼接伪造 `buvid3`，否则写接口会返回 `-403 账号异常,操作失败`。
- 心跳接口使用的 `aid` / `cid` 必须来自 `/x/web-interface/view`；解析不到 `cid` 时跳过该视频或让任务失败，不伪造 cid。

## 6. 错误码映射

| 业务码 | 处理 |
| --- | --- |
| `0` | 成功 |
| `-101` / `-111` | 转为 `AppError::Relogin`，提示重新扫码 |
| `-400` | 转为 `Upstream`，提示请求参数错误 |
| `-403` | 转为 `Upstream`，保留上游 message 并提示账号异常/权限不足/设备指纹；**不得**标记 `relogin` |
| `-352` / `-412` / `-799` | 转为 `Upstream`，提示“可能触发风控或请求过快，请增大延迟” |
| `-509` | 转为 `Upstream`，提示请求过于频繁 |
| `34005` | 当前视频已达投币上限：换下一个；重查经验，确认每日上限后才结束 |
| `86002` | 兼容分支：该视频已投过，跳过该视频换下一个，不结束任务 |
| 其他 | `Upstream`，只回显路径、码、上游 message（已脱敏） |

## 7. 扫码登录

- `GET /x/passport-login/web/qrcode/generate` → `{ url, qrcode_key }`。
- `GET /x/passport-login/web/qrcode/poll?qrcode_key=...` → 内层 `code`：
  - `86101` 未扫码、`86090` 已扫码、`86038` 已过期、`0` 成功。
- 成功时 Cookie 在内层 `data.url` 的查询串里，解析后立即：
  1. 调 `nav` 校验；
  2. 服务端内存暂存（180 秒、一次性）；
  3. 前端用一次性 `qrcode_key` 调 `POST /api/accounts` 落库（加密）。
- Cookie 不得经过前端 JS 可读的位置；二维码内容与 `qrcode_key` 都不得写日志。

## 8. 直播 / 粉丝勋章规则

- 只调用这几个公开接口：`GetMyMedals`、`fansMedal/wear`、`WebGetSignInfo`、`DoSign`。
- 必须**先拉列表再筛选**：先按 `skip_level`（跳过 ≥ 设定等级的牌子）及主播 UID `whitelist_uids`（优先）/ `blacklist_uids` 过滤，再处理点亮、自定义次数点赞（1–1000，分批上报）与弹幕（默认关闭，1–10 条）。
- 直播间的弹幕与点赞共用过滤后的粉丝牌列表：房间号取自勋章的 `roomid`，主播 UID 取自 `target_id`；
  单个房间被禁言/拉黑/未开播只跳过该房间，不影响其他牌子；今日亲密度已满（`today_feed >= day_limit`）的牌子也跳过。
- **不得实现送礼**（含免费礼物）：涉及真实消费与余额校验，属于高风险/付费任务范畴。
  同理不得模拟弹幕、不得伪造观看时长协议。
- `DoSign` 官方已下线：返回非 0 时转成「跳过」，不记为失败。
- `wear` 的 `csrf` / `csrf_token` 只能取 Cookie 里的 `bili_jct`，禁止打印。

## 9. 大会员与漫画

- 大会员大积分：先 `GET /x/vip/vip_center/sign_in/three_days_sign` 查今日状态；未签到才 `POST /pgc/activity/score/task/sign2`（form `csrf`）。非大会员 / 已签到 → 记 skipped，
  不要当成失败重试。**不做**「浏览任务」——它要求在站内真实浏览并上报。
- 漫画：先 `POST .../GetClockInInfo` 查 `status`，为 0 才 `POST .../ClockIn`（form `platform=android`）。
  漫画返回的 `code` 可能是数字也可能是字符串（`"invalid_argument"` 表示已签到），必须按
  `serde_json::Value` 解析，不能直接反序列化成 `i64`。

### 大会员权益

- 先 `GET /x/vip/privilege/my`：`is_vip == false` 直接跳过；否则只领 `state == 0` 且 `type` 在 1..=7 的项。
- `type=8`（游戏礼盒）/ `type=9`（每日经验）要求先完成观看等前置任务，**不自动领**。
- 返回 `69801`（已领取过）记为 info，不算失败；`69800` 记为上游繁忙错误。
- 若列表显示未领但领取接口全部返回 `69801`（竞态），整项记为 `skipped`，不得报「领取 0 项」成功。

### 重复运行与本地跳过

- 执行器按配置时区的本地日界读取 `task_logs` 中今日 `success` 的任务（`logs::completed_today`）；再次运行时直接记 `skipped`，不再发业务请求。
- `login_check` 始终执行；`unfollow` 仅手动运行且不参与本地跳过。
- 复合任务只在整项结束时写 `success` 日志（粉丝牌、权益领取、取关的单项进展写 `info`），避免半途成功被误当作已完成。

### 银瓜子换硬币（默认关闭）

- `/xlive/revenue/v1/wallet` 与 `/xlive/revenue/v1/wallet/silver2coin` **未收录于 bilibili-API-collect**，
  属社区通用端点，随时可能变更。因此 `[tasks.silver2coin] enabled` 可独立关闭，改动前先评估风险。
- 强制前置校验：先查余额，**查询失败即中止**；`silver < 700` 直接跳过，不发兑换请求。
- 当日已成功兑换后再次运行直接跳过（每天一次），不再查钱包或重复兑换。
- 任何改动都必须保留这两道保护，并在 README 说明端点来源的可靠性问题。

## 10. 推送

- 推送走 `src/notify.rs`，渠道：telegram / wecom / dingtalk / bark / pushplus / serverchan / webhook / milky。
- 推送标题为项目英文名 `bili-routine-rs`（单独一行）；正文按运行类型与账号分块（账号名、结果、错误摘要），发送前过 `redact::scrub()`。
- 渠道 URL 必须是 http(s)；未配置凭据的渠道记「未配置（已跳过）」，不算失败。
- 推送失败**不得**影响任务结果，只记 warn。

## 11. 禁止事项

- 不实现：验证码识别/打码、指纹伪造库、设备农场、批量账号池、付费任务代做。
- 高风险 / 破坏性任务（B 币券充电 `charge`、批量取关 `unfollow`、`live_medal` 中的直播间弹幕/点赞、天选时刻抽奖）
  一律默认 `enabled = false`，必须由用户在 `/tasks` 页显式开启并填写目标（`up_mid` / `uids` / `room_id`）。
  实现时必须带硬保护：仅用券且券余额为 0 中止 / dry-run + 二次确认 / 奖品白名单，
  并在本节与 README 写明保护措施。未填目标（`up_mid == 0`、`uids` 为空、`room_id == 0`）时任务必须直接跳过。
- 不实现：挂机刷亲密度、伪造观看时长协议、抓包客户端 App 接口。
- 不请求需要签名的私有接口。
- 不把“自动化”伪装成“保证安全”；任何风控后果由使用者自担。
