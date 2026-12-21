# 变更单｜WebUI 保存配置必须可用（容器默认读写挂载）

> 提出：2026-12-21 用户要求「需要能正常保存」。
> 起因：`docker-compose.yml:20` 默认以 `:ro` 只读挂载 `./config.toml:/data/config.toml`，
> 而 WebUI 保存走 `Settings::save()` 写 `/data/config.toml`（`src/config.rs:484-497`），
> 只读挂载下必然写入失败；README 多处说法自相矛盾（`:253` 说保存即写入并热生效，`:259-260` 说只读、请改宿主机再重启）。
> 文档里虽然有一句"需要持久化就自己去 :ro"（`README.md:356-357`），但默认开箱体验是坏的，本次把默认改成可用。

## 根因与方案

- **根因**：只读挂载 + 容器以 uid 65532（distroless nonroot）运行；即使去掉 `:ro`，宿主机 `./config.toml` 属主不是 65532 时仍会 `Permission denied`（与 `./data` 目录同理）。
- **方案**：把默认挂载改为**读写**，并在文档里补齐宿主机属主要求。**不改 Rust 代码、不改 API、不改前端**（`Settings::save()` 直接原地 `std::fs::write` 到已有 inode，对单文件 bind mount 可用；不要改成 temp+rename，单文件 bind mount 上 rename 会 EBUSY）。

## 改动清单

| # | 位置 | 现状 | 改为 |
| --- | --- | --- | --- |
| 1 | `docker-compose.yml:16-20` | 注释"以只读方式挂进来"；`- ./config.toml:/data/config.toml:ro` | 注释说明以读写方式挂载，WebUI 保存直接写回宿主机 `./config.toml`；挂载行去掉 `:ro`（写成 `- ./config.toml:/data/config.toml`），并注明宿主机文件需对 uid 65532 可写（`sudo chown 65532:65532 config.toml`） |
| 2 | `README.md:259-260` | "挂载方式是只读的，所以请在宿主机上改，然后重启容器" | 改为：容器内 `/data/config.toml` 对应宿主机 `./config.toml`，读写挂载，WebUI 保存直接写回宿主机；在宿主机直接改也行，但需重启容器（或经 WebUI 再保存一次）才热生效 |
| 3 | `README.md:356-357` | "默认以只读挂载…若要 WebUI 持久化请自己去掉 :ro" | 改为：默认即读写挂载，WebUI 保存直接持久化；并说明属主/权限要求（`sudo chown 65532:65532 config.toml`，`data/` 同理） |
| 4 | `README.md:447` | "compose 把 `./config.toml` 只读挂到这里" | 改为"读写挂载" |
| 5 | `README.md:544`（常见问题） | "在宿主机改完需要重启容器（文件是只读挂载进去的）" | 改为：WebUI 改立即生效；宿主机改文件后需重启容器（或经 WebUI 再保存一次）才热生效 |
| 6 | `README.md` 快速开始（约 155-207 行） | 只写 `cp config.example.toml config.toml` / `cp .env.example .env` | 增加属主步骤：`mkdir -p data && sudo chown 65532:65532 config.toml && sudo chown -R 65532:65532 data`（Windows/Docker Desktop 可省略，注明） |

> 不要动：`src/` 任何代码、`src/config.rs`、`web/`、`Dockerfile` 指令、`.env.example`、`AGENTS.md`、CI 配置。

## 验收

- `docker compose config` 输出中 `./config.toml:/data/config.toml` 不再带 `:ro`。
- 仓库内 `grep -rn "config.toml:ro"` 与 `grep -rn "只读挂载"` 无残留（README 与 docker-compose 的旧说法全部更新）。
- 真实容器验证（在 Ubuntu 的 `bili-routine-rs` 目录）：`docker compose up -d --build` 后，用 WebUI 或 `POST /api/settings` 改一个字段，返回 200；宿主机 `./config.toml` 对应字段确实变化；重启容器后配置仍在。
- 若宿主机文件属主不对，保存返回明确错误（不 500 崩溃）；按文档 `chown 65532:65532 config.toml` 后成功。
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo build --release` 全绿（未改代码，应保持绿）。
- 提交推送后 CI 四 job 全绿。
