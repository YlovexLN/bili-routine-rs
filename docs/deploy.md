# 部署与首次使用

默认端口 **23386**，WebUI 地址 <http://localhost:23386>。

## 快速开始（10 分钟）

### 1. 准备文件

```bash
mkdir -p bili-routine-rs && cd bili-routine-rs
# 把仓库里的 docker-compose.yml、Dockerfile、config.example.toml、.env.example 放到这个目录
cp config.example.toml config.toml    # 主配置：任务开关、Cron、节奏都在这里
cp .env.example .env                  # 只放密钥这几项

# 容器以 uid 65532 运行：config.toml 与 data/ 需对该 uid 可写，WebUI 保存才能落盘
mkdir -p data && sudo chown 65532:65532 config.toml && sudo chown -R 65532:65532 data
```

> Windows / Docker Desktop 可省略上面的 `chown` 步骤（挂载文件权限由 Docker Desktop 处理）。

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

> `ENCRYPTION_KEY` 只能在首次部署时生成一次并妥善保存，而且**只能**用环境变量提供（它不会被写进 `config.toml`，这是刻意的：密钥不进文件，避免误提交）。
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

- 配了就**强制校验**（至少 8 个字符，否则拒绝启动），打开 WebUI 要先登录，`/api/*` 需要 Bearer 令牌或登录会话；
- 不配就免登录，打开即用；
- 外部脚本要调用 `/api/*`，还需要在「系统设置 → HTTP API」中开启开关（默认关闭，详见 [api.md](api.md)）。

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
- 设了 `WEBUI_TOKEN`：会跳转到登录页，输入令牌登录；也可以直接访问 <http://localhost:23386/login?token=你的WEBUI_TOKEN> 一步完成登录。

### 6. 扫码登录 B 站

1. 首页点击「添加账号」或导航到「扫码登录」。
2. 点击「生成二维码」，用 B 站手机客户端扫码。
3. 手机上确认后，页面会自动保存账号并跳回首页。
4. 在首页点击该账号的「运行」，或等定时任务触发。

### 7. 按需配置任务

打开 <http://localhost:23386/tasks>，每个任务一张卡片，点进去就是它自己的设置页。详见 [usage.md](usage.md)。

## 配置与部署注意事项

1. **推送、调度、访问令牌与 HTTP API 开关支持热生效**：在 WebUI 保存设置后，会写入当前 `CONFIG_FILE`（默认 `config.toml`），定时调度、推送渠道与凭据、WebUI 访问令牌与 API 开关均立即生效；修改 `web.bind`、`db_path`、`timezone` 或 `schedule.max_concurrency` 需要重启生效。
2. **容器内的 `config.toml` 挂载**：默认 `docker-compose.yml` 以读写方式挂载 `./config.toml:/data/config.toml`，WebUI 保存会直接写回宿主机 `./config.toml` 并持久化。容器以 uid 65532 运行，宿主机文件与目录需对该 uid 可写（`sudo chown 65532:65532 config.toml`，`data/` 同理：`sudo chown -R 65532:65532 data`），否则保存会报权限错误。
3. **`config.toml` 里的 `db_path` 在容器部署中被 `DB_PATH=/data/bili.db` 覆盖**，确保 SQLite 稳定落在数据卷内。

## Cron 配置

- 使用 5 段表达式：`分 时 日 月 星期`，例如：
  - `0 9 * * *` 每天 09:00
  - `30 7 * * 1-5` 工作日 07:30
  - `*/30 * * * *` 每 30 分钟（**不建议**，会频繁请求）
- 写 `config.toml` 的 `schedule.cron`，或在 WebUI「系统设置 → 默认参数」修改并保存；保存后立即重载调度器，无需重启。
- 时区由 `timezone`（容器内通常被 `TZ` 覆盖）决定（`chrono-tz` 编译期时区数据），改时区需要重启容器。
- `schedule.max_concurrency` 也走重启才完全生效。

## 数据与备份

- 所有数据都在 `./data/bili.db`（SQLite，WAL 模式），复制该文件即完成备份。
- 数据库有 4 张表：`accounts`、`task_logs`、`runs`、`settings`。其中 `settings` 表是历史遗留，配置已经全部搬到 `config.toml`，程序不再读写它。
- `accounts.cookie_encrypted` 是 AEAD 密文；**没有 `ENCRYPTION_KEY` 无法恢复**，请与数据库分开备份密钥。
- 配置文件（`config.toml`）也要一起备份；它和数据库是配套的，缺一个都跑不起来。

## 镜像与体积

- 多阶段构建：`cargo-chef` 预编译依赖 → 运行镜像基于 `gcr.io/distroless/cc-debian12:nonroot`。
- 运行镜像只包含二进制（+ distroless 自带的 CA 证书与 glibc），以 uid 65532 非 root 运行。
- 时区数据由 `chrono-tz` 编译期嵌入，运行期不依赖 `/usr/share/zoneinfo`；前端静态资源由 `rust-embed` 嵌入二进制，运行期不读盘。
- 镜像里没有 `curl`/`wget`，健康检查用二进制自身：`bili-routine-rs --healthcheck`（成功返回 0）。
- 容器工作目录是 `/data`，也就是 `config.toml` 的查找位置（compose 把 `./config.toml` 读写挂载到这里）。
- 实测（本仓库一次 release 构建）：二进制约 **7.8 MB**；进程空闲 RSS 约 **9 MB**（`WorkingSet`）。
- 容器里可用 `docker stats bili-routine-rs` 观察内存。

## 部署常见问题

**Q：启动后容器一直重启？**
A：先看 `docker compose logs -f`。最常见原因是没设置 `ENCRYPTION_KEY`，或者 `config.toml` 格式写错了（日志会明确提示是哪个文件的哪一行）。

**Q：打开 23386 端口打不开页面？**
A：依次检查：容器是否在跑（`docker compose ps`）、端口是否被占用、`config.toml` 的 `web.bind` 与 `.env` 的 `PORT` 是否一致、compose 的 `ports` 两端是否对得上。

**Q：我改了 `config.toml`，为什么没生效？**
A：在 WebUI 里改立即生效；在宿主机直接改完需要重启容器（或经 WebUI 再保存一次）才热生效。

**Q：忘记 WebUI 令牌怎么办？**
A：修改 `.env` 里的 `WEBUI_TOKEN` 后 `docker compose up -d` 重建容器即可，不影响已保存的账号。也可以直接删掉该行（留空）暂时走免登录。

**Q：WebUI 完全不要求登录，正常吗？**
A：正常。`WEBUI_TOKEN` 是可选的，没配置就免登录，适合本机自用。要在外网访问就一定要配。

**Q：可以多开吗？**
A：同一份数据库（`./data`）只能被一个容器实例挂载，请勿对同一目录启动多个实例。