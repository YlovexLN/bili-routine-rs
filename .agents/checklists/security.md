# 安全检查表

任何改动提交前必过。发现不符合的项，先修再提交。

## 1. 凭据

- [ ] 没有新增明文 Cookie 字段（数据库只允许 `accounts.cookie_encrypted`）
- [ ] Cookie 仍然经 `CryptoKey::encrypt_str()` 后落库
- [ ] 密钥文件内容非法/环境变量格式错误时仍拒绝启动；密钥自动生成失败不会静默跳过（`Settings::validate()` 未被绕过）
- [ ] `config/config.toml` 与 `config.example.toml` 中不含真实密钥（尤其没有 `ENCRYPTION_KEY`）
- [ ] `config/config.toml` 本身没有被提交（`.gitignore` 覆盖）
- [ ] `encryption.key` 没有被提交（`.gitignore` 覆盖），日志与错误信息不回显密钥内容
- [ ] 新增的错误信息不含 Cookie、`bili_jct`、密钥
- [ ] 新增的日志不含 Cookie、`bili_jct`、`qrcode_key`、`WEBUI_TOKEN`、密钥
- [ ] 新增的结构体若含敏感字段，已使用 `Secret` 或自定义 `Debug`/`Serialize`

## 2. 脱敏与日志

- [ ] 所有写入 `task_logs` 的文本都经过 `logs::insert()`（内部会 `scrub()`）
- [ ] 所有推给 SSE 的文本都经过 `EventBus`（内部会 `scrub()`）
- [ ] 上游 HTTP 错误不回显响应体
- [ ] 新增 `tracing::info!/warn!/error!` 时，参数中不含用户可控的原始字符串（或已 scrub）
- [ ] `src/selftests/security.rs` 中的 canary 断言仍然通过

## 3. 认证与授权

- [ ] 新增的 `/api/*` 路由在 `require_api_auth` 保护范围内（未被放进公开组）
- [ ] 新增的页面路由在 `require_page_auth` 保护范围内
- [ ] 非 GET 操作在会话认证下要求 CSRF 头
- [ ] 没有引入“跳过认证”的开关或调试后门
- [ ] `WEBUI_TOKEN` 语义正确：未配置 → 免登录；已配置 → 强制校验且最短 8 字符（`MIN_WEBUI_TOKEN_LEN`）
- [ ] 免登录形态没有被写进默认部署配置（`docker-compose.yml` 不应默默留空 `WEBUI_TOKEN`）
- [ ] 文档（README）提示了“未配置 `WEBUI_TOKEN` 时不要暴露到公网”

## 4. 输入校验

- [ ] 每个 handler 的输入都做了类型 + 范围校验
- [ ] 没有 `unwrap()` / `expect()` 处理外部输入
- [ ] SQL 全部使用参数绑定
- [ ] 静态资源路径经过 `sanitize_asset_path()`
- [ ] 模板中没有任何未转义的输出（没有 `|safe`）
- [ ] 请求体大小限制仍为 64 KiB
- [ ] `/api/tasks/<id>` 对未知 id 返回 404，不是 panic 或 500

## 5. 前端

- [ ] 没有把 Cookie/密钥写入 DOM、`localStorage`、URL
- [ ] 动态内容使用 `textContent` 而非 `innerHTML`
- [ ] 二维码以 SVG 内联渲染，未引入外部图片服务
- [ ] CSP 未放宽（无 `unsafe-inline` / `unsafe-eval`）
- [ ] 设置页 / 任务页表单里没有回显 `ENCRYPTION_KEY`

## 6. 依赖与供应链

- [ ] 新增依赖许可证与 AGPL-3.0 兼容
- [ ] 没有新增运行期下载（不引入运行时远程资源）
- [ ] 未手改 `static/`；Docker 镜像构建会从 `web/` 现场构建前端，本地 `cargo build` 前已执行 `vite build` 更新 `static/`

## 7. 仓库卫生

- [ ] 未提交 `.env`、`config/config.toml`、`data/`、`*.db`
- [ ] 未提交日志文件、截图中的真实账号信息
- [ ] `git status` 中没有意外的二进制或大文件
