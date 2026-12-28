# 镜像构建：Node 阶段从 web/ 现场构建前端 → cargo-chef 预编译依赖 → distroless nonroot 运行。
# 仓库里的 static/ 只供本地 cargo 构建使用；builder 会清空并替换为 frontend 阶段的新产物。
# 持久化目录固定：配置 /config、数据 /data，两者在镜像里就归 nonroot。
# 根文件系统只读，健康检查用二进制自身的 --healthcheck。

FROM node:22-bookworm AS frontend

RUN npm install -g pnpm@11.9.0
WORKDIR /build/web
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY web/ ./
RUN pnpm exec vite build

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
# 用 frontend 阶段的新产物替换仓库里的静态文件，保证镜像内前端与 web 源码一致
RUN rm -rf /build/static
COPY --from=frontend /build/static /build/static
# 空目录只用来给运行阶段的 /config 与 /data 定属主，不携带任何内容
RUN mkdir -p /build/config /build/data
RUN cargo build --release --locked --bin bili-routine-rs

FROM gcr.io/distroless/cc-debian12:nonroot AS runtime

COPY --from=builder --chown=nonroot:nonroot \
    /build/target/release/bili-routine-rs /usr/local/bin/bili-routine-rs

# /config 与 /data 归属 nonroot：绑定挂载或命名卷首次创建即继承该属主
COPY --from=builder --chown=nonroot:nonroot /build/config /config
COPY --from=builder --chown=nonroot:nonroot /build/data /data

# BIND_ADDR 决定监听地址，PORT 只覆盖端口部分（--healthcheck 也读这两项）
ENV BIND_ADDR=0.0.0.0:23386 \
    PORT=23386 \
    TZ=Asia/Shanghai \
    RUST_LOG=info

# 工作目录固定为 /：相对路径 config/config.toml 与 data/ 正好落在 /config 与 /data
WORKDIR /
VOLUME ["/config", "/data"]
EXPOSE 23386

USER nonroot:nonroot

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["/usr/local/bin/bili-routine-rs", "--healthcheck"]

ENTRYPOINT ["/usr/local/bin/bili-routine-rs"]
