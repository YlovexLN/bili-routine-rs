# 安全规则

本项目的核心风险是**账号凭据泄露**。任何改动都要先问：这会不会让 Cookie 出现在不该出现的地方？

## 1. 凭据加密

- Cookie 必须以 AEAD（`chacha20poly1305`）加密后写入 SQLite 的 `accounts.cookie_encrypted`。
- 密钥默认首次启动自动生成在数据目录的 `data/encryption.key`（64 位十六进制 = 32 字节，Unix 权限 0600）并持久化复用；也可用环境变量 `ENCRYPTION_KEY` 覆盖（优先级更高）。
- 密钥文件内容非法（非 64 位十六进制）、写入失败或环境变量格式错误时**拒绝启动**。
- 密钥**不写进配置文件**：`config/config.toml` 和 `config.example.toml` 里**不得**出现 `ENCRYPTION_KEY`
  （`Settings` 的该字段带 `#[serde(skip)]`，`Settings::save()` 不会写回）。
- `encryption.key` 与 `.env` 一样不进 git（`.gitignore` 覆盖）。
- 密文格式：`base64(0x01 || nonce(12) || ciphertext+tag)`，带 AAD `bili-routine-rs/cookie/v1`。
- 解密失败不区分“格式错 / 密钥错 / 被篡改”，统一返回“解密失败，请确认加密密钥未变更”。
- 删除或更换密钥（`encryption.key` 或 `ENCRYPTION_KEY`）会让所有已存 Cookie 失效，必须在 README 中说明。

## 2. 日志与错误脱敏

- 敏感键名（`SESSDATA`、`bili_jct`、`buvid3`、`Cookie`、`ENCRYPTION_KEY`、`WEBUI_TOKEN`、`qrcode_key` 等）的值一律不得出现。
- `Secret` 包装类型：`Debug` / `Display` / `Serialize` 全部输出 `<redacted>`。
- `WebuiToken` 的 `Debug` 输出 `WebuiToken(<redacted>)`；内存里只保留 SHA-256 摘要，不保存原文。
- `CookieJar` 的 `Debug` 只输出“是否存在”，`Serialize` 输出占位符。
- 写入 `task_logs.message` 前必须经过 `redact::scrub()`，长度截断到 1000 字符。
- 上游 HTTP 错误只回显状态码与路径，**不回显响应体**（响应体可能回显 Cookie）。
- 新增日志时自检：把日志复制到 issue 里，是否可以说“安全”？

## 3. 认证与授权

- `WEBUI_TOKEN`（或配置项 `web.token`）是**可选**的 WebUI 访问令牌：
  - **不配置**（留空）→ 免登录，任何请求直接放行。只适用于本机或可信内网，
    README 必须提示**不要**把这种实例暴露到公网。
  - **配置了** → 强制校验：没有有效凭据的请求一律 401 / 302 → `/login`。
- 一旦配置，最少 8 个字符（`Settings::validate()` 用 `MIN_WEBUI_TOKEN_LEN` 校验），
  且只允许是明显的随机串；不得在文档、日志、CI 输出里回显真实值。
- 管理接口（`/api/*` 除 `/api/health`、`/api/version`）与所有页面路由都必须认证。
- 三类凭据：
  - `Authorization: Bearer <WEBUI_TOKEN>`（脚本/CLI 用）
  - `X-Webui-Token: <WEBUI_TOKEN>`（脚本/CLI 用）
  - 浏览器会话 Cookie `bili_session`（`HttpOnly`、`SameSite=Lax`，7 天过期）
- 写操作（非 GET/HEAD）若使用会话认证，必须带 `X-CSRF-Token`，且与 `bili_csrf` Cookie 一致（双提交）。
  用 Bearer 令牌认证的请求豁免 CSRF（本就不依赖浏览器自动携带的凭据）。
- 页面未登录一律 `302 → /login`；`/login` 与 `/auth` 必须匿名可访问。
- 会话表是内存态：重启后需要重新登录，这是刻意取舍（避免会话令牌落盘）。

## 4. 输入校验

| 输入 | 规则 |
| --- | --- |
| 账号 id | `i64`，路径参数；不存在返回 404 |
| 账号名称 | 去控制字符，最长 64 字符，空则回退“未命名账号” |
| Cookie 粘贴 | 解析后必须能组成有效请求头，否则 400 |
| `qrcode_key` | 8–64 位 `[A-Za-z0-9_-]`，一次性使用 |
| 静态资源路径 | `sanitize_asset_path()`：拒绝 `..`、`/` 开头、反斜杠、非白名单字符 |
| 配置 / 任务页 JSON | `Settings::validate()` + `validate_cron()`；未知任务 id 返回 404 |
| 配置文件 `config/config.toml` | 解析失败直接拒绝启动或返回 400，不静默忽略坏配置 |
| 请求体大小 | 全局 `DefaultBodyLimit` 64 KiB |

## 5. 密钥管理

- 密钥默认来自数据目录的 `encryption.key`（自动生成，不进 git），也允许环境变量 `ENCRYPTION_KEY` 覆盖。
- 不得写进代码、日志、数据库、配置文件、CI 输出、issue、截图。
- `.env.example` 只能是占位符或留空注释，例如 `# ENCRYPTION_KEY=`（不要求用户填写）。
- `config/config.toml` 与 `config.example.toml` 中不得出现真实密钥；`config/config.toml` 与 `encryption.key` 本身不进 git。
- 推送凭据（telegram / bark / serverchan 等）只放 `config/config.toml`，模板里一律留空。
- CI 中的测试密钥必须是明显占位符（如 `ci-webui-token-placeholder-000`）。

## 6. 容器与网络

- 容器以非 root 运行（distroless 的 `nonroot:nonroot`，uid 65532；根文件系统只读，丢弃全部 capabilities）。
- `docker-compose.yml` 开启 `read_only`、`cap_drop: ALL`、`no-new-privileges`。
- 默认监听 `0.0.0.0:23386`（`web.bind`，可用 `PORT` 覆盖端口）。
- README 必须提示：不要把端口直接暴露到公网，建议反代 + HTTPS；
  未配置 `WEBUI_TOKEN` 时**尤其**不能暴露——那等于任何人都能操作你的账号任务。

## 7. 测试要求

- `src/selftests/security.rs` 必须覆盖：CookieJar 的 Debug/Serialize、Secret 的 Debug/Serialize、`scrub()`、错误 Display。
- 集成测试必须断言：API 响应与数据库里都不出现测试 Cookie 明文。
- 认证相关必须覆盖两种状态：配置了 `WEBUI_TOKEN`（强制校验）与未配置（放行），
  以及带/不带 CSRF 头的写请求。
- 新增敏感数据结构时，同步在 `src/selftests/security.rs` 加“canary”断言（用一个不可能出现在生产里的标记字符串）。
