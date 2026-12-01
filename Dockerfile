# syntax=docker/dockerfile:1

# ---------------------------------------------------------------------------
# bili-routine-rs 镜像构建（多阶段 + 依赖缓存分层）
#
#   0) 前端产物：static/app.css（Tailwind）、static/vendor/motion.min.js（esbuild）、
#      src/templates/icons.html（Lucide 精灵表）**已预构建并提交进仓库**，
#      由 rust-embed / askama 直接编进二进制。
#      => 构建镜像不需要 Node、pnpm 或 web/ 目录，也不要在本文件里加 Node 阶段：
#         那会让镜像与构建上下文多出几百 MB，违背「单二进制、Rust 构建不依赖 Node」的设计。
#      => 改了模板或样式后，请在提交前执行 `cd web && pnpm install && pnpm run build`
#         重新生成产物（见 README「前端开发」）；CI 的 frontend 任务会校验产物与源码是否同步。
#
#   1) chef/builder：cargo-chef 预编译依赖，源码变化只重编本 crate
#   2) runtime：distroless/cc-debian12:nonroot
#      * 非 root（distroless nonroot 的 uid 65532）运行
#      * 自带 CA 证书与 glibc，满足 rustls 出网需求
#      * 时区数据由 chrono-tz 编译期嵌入二进制，运行时不需要 /usr/share/zoneinfo
#      * 模板与静态资源由 askama / rust-embed 嵌入二进制，运行阶段无需拷贝
#      * 镜像里没有 curl/wget，健康检查用二进制自身的 `--healthcheck`
#
# 配置读取路径：
#   程序按「启动时的工作目录」找 config.toml（可用 CONFIG_FILE 覆盖），
#   所以 WORKDIR 必须和 config.toml 的挂载点一致。这里统一为 /data：
#     * docker-compose.yml 把宿主机 ./config.toml 挂到 /data/config.toml（只读）
#     * /data 同时是数据卷，容器根文件系统可以保持只读
#     * DB_PATH 由 compose 覆盖为 /data/bili.db（优先级高于 config.toml 里的相对路径）
# ---------------------------------------------------------------------------

FROM rust:slim-bookworm AS chef

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        pkg-config \
    && rm -rf /var/lib/apt/lists/* \
    && cargo install cargo-chef --locked --version ^0.1

WORKDIR /build

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /build/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json

COPY . .
RUN cargo build --release --locked --bin bili-routine-rs

# ---------------------------------------------------------------------------

FROM gcr.io/distroless/cc-debian12:nonroot AS runtime

COPY --from=builder --chown=nonroot:nonroot \
    /build/target/release/bili-routine-rs /usr/local/bin/bili-routine-rs

# BIND_ADDR 决定监听地址；PORT 只覆盖端口部分。
# 两者都保留：只改 PORT=xxxx 即可换端口，主机名继续沿用 BIND_ADDR。
# --healthcheck 也读这两项来拼健康检查 URL。
ENV BIND_ADDR=0.0.0.0:23386 \
    PORT=23386 \
    DB_PATH=/data/bili.db \
    TZ=Asia/Shanghai \
    RUST_LOG=info

# 工作目录 = config.toml 的查找位置（程序按相对路径 "config.toml" 读取）
WORKDIR /data
VOLUME ["/data"]
EXPOSE 23386

USER nonroot:nonroot

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["/usr/local/bin/bili-routine-rs", "--healthcheck"]

ENTRYPOINT ["/usr/local/bin/bili-routine-rs"]
