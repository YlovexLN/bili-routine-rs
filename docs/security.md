# 安全说明与风控

## 安全说明

- Cookie 使用 AEAD（ChaCha20-Poly1305）加密后写入 SQLite，密文格式带版本号与 AAD。
- Cookie 加密密钥默认自动生成在数据目录的 `data/encryption.key`（Unix 权限 `0600`），也可用环境变量 `ENCRYPTION_KEY` 覆盖（优先级更高）。密钥文件内容非法时启动报错并退出（退出码 2）。**删除或更换密钥会导致已保存的 Cookie 全部无法解密**，需要重新扫码登录。
- 日志中不输出 Cookie、`bili_jct`、`SESSDATA`、密钥；所有日志文本还会再经过一次脱敏兜底。
- 配置了 `WEBUI_TOKEN` 时管理接口必须认证；页面未登录会跳转 `/login`。未配置时 WebUI 免登录——**只适合本机或可信内网**。
- 配置了 `WEBUI_TOKEN` 后，外部脚本调用 `/api/*` 还需要在「系统设置 → HTTP API」开启（默认关闭）；开启前必须已设置令牌，开启后所有调用需要令牌或登录会话验证。
- 静态资源路径做了白名单校验，防止路径穿越。
- **不要把 23386 端口直接暴露到公网**。如需远程访问，请用 Nginx/Caddy 反代并启用 HTTPS，同时设置较长的 `WEBUI_TOKEN`。
- 容器以非 root（distroless 的 `nonroot`，uid 65532）运行，丢弃全部 capabilities，根文件系统只读；镜像内 `/config` 与 `/data` 属主都是 65532，绑定挂载时宿主机目录需先 `sudo chown -R 65532:65532 config data`，无需放宽权限或用 root 运行。
- `config/config.toml` 里可能含推送凭据，**不要提交到任何仓库**；`encryption.key` 与 `WEBUI_TOKEN` 不要提交到仓库，需要注入时可用 `ENCRYPTION_KEY` / `WEBUI_TOKEN` 环境变量。
- 备份与密钥保存见 [deploy.md](deploy.md#数据与备份)。

## 关于风控

本项目：
- 只调用公开的 Web 接口，内置随机延迟、合理的 User-Agent 与请求间隔，全部可配置；
- 每次动作前先查询状态，已完成的不会重复执行；
- **不保证**不被风控、不保证一定拿满经验，也不提供验证码/风控绕过功能。

如果你的账号触发了风控，请增大 `network.delay_min_secs` / `network.delay_max_secs`，并把 `schedule.max_concurrency` 设为 1。
