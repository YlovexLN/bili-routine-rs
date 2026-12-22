# 部署与首次使用

默认端口 **23386**，WebUI 地址 <http://localhost:23386>。

## 快速开始

首次启动会自动在数据卷 `bili-routine-rs-data`（容器内 `/data`）下生成 `config.toml` 与 `encryption.key`，**不需要提前准备配置文件、手动生成密钥或调整宿主机权限**。

### 方式一：Docker Compose（推荐）

```bash
docker compose up -d
docker compose logs -f
```

### 方式二：docker run

```bash
docker run -d --name bili-routine-rs --restart unless-stopped \
  -p 23386:23386 \
  -v bili-routine-rs-data:/data \
  ghcr.io/ylovexln/bili-routine-rs:latest
```

容器以 uid 65532 非 root 运行；镜像内 `/data` 属主就是 65532，Docker 创建命名卷时会继承该属主，因此默认部署**不需要任何宿主机 `chown`**。WebUI 保存配置、写数据库与密钥都落在卷内。

### 首次启动生成的文件

| 位置（默认命名卷 `bili-routine-rs-data`） | 容器内 | 说明 |
| --- | --- | --- |
| 卷内 `config.toml` | `/data/config.toml` | 默认配置；可在 WebUI 保存或直接编辑 |
| 卷内 `encryption.key` | `/data/encryption.key` | Cookie 加密密钥（32 字节随机数，Unix 权限 `0600`），自动复用 |
| 卷内 `bili.db` | `/data/bili.db` | SQLite 数据库 |

`ENCRYPTION_KEY` 是必要项：Cookie 以 AEAD 加密入库，没有这把密钥已保存的 Cookie 无法解密。现在由程序自动生成并复用，无需手动执行 `openssl rand`；只有在迁移旧部署或想外部注入时才设置 `ENCRYPTION_KEY` 环境变量。**删除或更换密钥会让已保存的 Cookie 全部失效**，需要重新扫码登录。

### 迁移已有部署

旧版默认是绑定挂载 `./data:/data`，迁移到默认命名卷（原目录保留作备份）：

```bash
docker compose down
docker volume create bili-routine-rs-data
docker run --rm -v "$PWD/data:/from:ro" -v bili-routine-rs-data:/to alpine \
  sh -c 'cp -a /from/. /to/ && chown -R 65532:65532 /to'
docker compose up -d
```

- 已有旧 `config.toml`：放进数据卷的 `config.toml`（上面的迁移命令会一并带过去），或继续用 `CONFIG_FILE` 指向旧路径。
- 已有旧密钥：保留原来的 `ENCRYPTION_KEY` 环境变量，或把旧密钥写入卷内 `encryption.key` 后移除该环境变量（文件内容为 64 位十六进制单行）。
- 已有旧数据库：迁移到卷内 `bili.db` 即可，数据库与密钥需配套迁移。
- 仍想用宿主机 `./data`：把 compose 的卷改回 `./data:/data`，并在 Linux 上执行一次 `sudo chown -R 65532:65532 data`。

### （可选）设置 WebUI 访问令牌

WebUI 默认**免登录**，适合本机自用。如果这台机器可能被别人访问，就设置 `WEBUI_TOKEN`（至少 8 个字符）：

- Compose：在 `docker-compose.yml` 的 `environment` 里设置 `WEBUI_TOKEN`（或用同目录 `.env`），然后 `docker compose up -d`；
- docker run：追加 `-e WEBUI_TOKEN=<至少 8 个字符>`。

配了就**强制校验**，打开 WebUI 要先登录，`/api/*` 需要 Bearer 令牌或登录会话；不配就免登录。外部脚本要调用 `/api/*`，还需要在「系统设置 → HTTP API」中开启开关（默认关闭，详见 [api.md](api.md)）。

### 打开 WebUI 并扫码登录

浏览器访问 <http://localhost:23386>。没设 `WEBUI_TOKEN` 直接进入首页；设了会跳转到登录页，输入令牌登录（也可访问 <http://localhost:23386/login?token=你的WEBUI_TOKEN> 一步完成）。

1. 首页点击「添加账号」或导航到「扫码登录」。
2. 点击「生成二维码」，用 B 站手机客户端扫码。
3. 手机上确认后，页面会自动保存账号并跳回首页。
4. 在首页点击该账号的「运行」，或等定时任务触发。

### 按需配置任务

打开 <http://localhost:23386/tasks>，每个任务一张卡片，点进去就是它自己的设置页。详见 [usage.md](usage.md)。

> ⚠️ 免登录时**不要把 23386 端口暴露到公网**；远程访问请用 Nginx/Caddy 反代 + HTTPS，并设置 `WEBUI_TOKEN`。

## 配置与部署注意事项

1. **推送、调度、访问令牌与 HTTP API 开关支持热生效**：在 WebUI 保存设置后，会写入当前 `CONFIG_FILE`（默认 `config.toml`），定时调度、推送渠道与凭据、WebUI 访问令牌与 API 开关均立即生效；修改 `web.bind`、`db_path`、`timezone` 或 `schedule.max_concurrency` 需要重启生效。
2. **数据卷与 `config.toml`**：默认 `docker-compose.yml` 用命名卷 `bili-routine-rs-data` 挂载到 `/data`；镜像内 `/data` 属主为 uid 65532，命名卷首次创建继承该属主，**不需要宿主机 chown**。首次启动自动生成 `/data/config.toml`、`/data/encryption.key` 与 `/data/bili.db`，WebUI 保存直接写回卷内。若改用绑定挂载 `./data:/data`，Linux 需 `sudo chown -R 65532:65532 data`。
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

- 默认数据都在命名卷 `bili-routine-rs-data`（容器内 `/data`）：`bili.db`（SQLite，WAL 模式）、`config.toml` 与 `encryption.key`。备份：
  ```bash
  docker run --rm -v bili-routine-rs-data:/data:ro -v "$PWD:/backup" alpine \
    tar czf /backup/bili-data.tgz -C /data .
  ```
  恢复时把归档解回卷（`tar xzf /backup/bili-data.tgz -C /data`）再启动容器。使用绑定挂载时直接复制 `./data` 目录即可。
- 数据库有 4 张表：`accounts`、`task_logs`、`runs`、`settings`。其中 `settings` 表是历史遗留，配置已经全部搬到 `config.toml`，程序不再读写它。
- `accounts.cookie_encrypted` 是 AEAD 密文；**没有 `encryption.key`（或对应的 `ENCRYPTION_KEY`）无法恢复**，请把密钥与数据库一起备份。
- 配置文件（`config.toml`）也要一起备份；它和数据库是配套的，缺一个都跑不起来。

## 镜像与体积

- 多阶段构建：`cargo-chef` 预编译依赖 → 运行镜像基于 `gcr.io/distroless/cc-debian12:nonroot`。
- 运行镜像只包含二进制（+ distroless 自带的 CA 证书与 glibc），以 uid 65532 非 root 运行；镜像内 `/data` 属主为 65532，命名卷继承后开箱可写。
- 时区数据由 `chrono-tz` 编译期嵌入，运行期不依赖 `/usr/share/zoneinfo`；前端静态资源由 `rust-embed` 嵌入二进制，运行期不读盘。
- 镜像里没有 `curl`/`wget`，健康检查用二进制自身：`bili-routine-rs --healthcheck`（成功返回 0）。
- 容器工作目录是 `/data`，也就是 `config.toml` 的查找位置（首次启动自动生成 `/data/config.toml`）。
- 实测（本仓库一次 release 构建）：二进制约 **7.8 MB**；进程空闲 RSS 约 **9 MB**（`WorkingSet`）。
- 容器里可用 `docker stats bili-routine-rs` 观察内存。

## 部署常见问题

**Q：启动后容器一直重启？**
A：先看 `docker compose logs -f`。默认命名卷应可直接写入；如果你改用了绑定挂载 `./data:/data`，需先 `sudo chown -R 65532:65532 data`。另一个常见原因是 `config.toml` 格式写错了（日志会明确提示是哪个文件的哪一行）。

**Q：打开 23386 端口打不开页面？**
A：依次检查：容器是否在跑（`docker compose ps`）、端口是否被占用、`config.toml` 的 `web.bind` 与 `PORT` 环境变量是否一致、compose 的 `ports` 两端是否对得上。

**Q：我改了 `config.toml`，为什么没生效？**
A：在 WebUI 里改立即生效；在宿主机直接改完需要重启容器（或经 WebUI 再保存一次）才热生效。

**Q：忘记 WebUI 令牌怎么办？**
A：修改 `WEBUI_TOKEN` 环境变量（Compose 写在 `environment` 或同目录 `.env`，docker run 用 `-e`）后重建容器即可，不影响已保存的账号；也可以直接编辑卷内 `config.toml` 的 `web.token` 并重启。想暂时走免登录就把该值留空。

**Q：WebUI 完全不要求登录，正常吗？**
A：正常。`WEBUI_TOKEN` 是可选的，没配置就免登录，适合本机自用。要在外网访问就一定要配。

**Q：加密密钥在哪里？需要手动生成吗？**
A：不需要。首次启动会自动生成在 `/data/encryption.key`（默认命名卷内），每次启动复用。只有迁移旧部署想沿用已有密钥，或想外部注入时，才设置 `ENCRYPTION_KEY`（优先级高于密钥文件）。

**Q：可以多开吗？**
A：同一个命名卷（`bili-routine-rs-data`）只能被一个容器实例使用，请勿对同一份数据启动多个实例。
