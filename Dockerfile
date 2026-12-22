# 镜像构建：cargo-chef 预编译依赖 → distroless nonroot 运行。
# static/ 已预构建并提交，构建不需要 Node（不要加 Node 阶段）。
# WORKDIR /data 是数据卷，首次启动自动生成 config.toml 与 encryption.key；
# 根文件系统只读，健康检查用二进制自身的 --healthcheck。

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

FROM gcr.io/distroless/cc-debian12:nonroot AS runtime

COPY --from=builder --chown=nonroot:nonroot \
    /build/target/release/bili-routine-rs /usr/local/bin/bili-routine-rs

# BIND_ADDR 决定监听地址，PORT 只覆盖端口部分（--healthcheck 也读这两项）
ENV BIND_ADDR=0.0.0.0:23386 \
    PORT=23386 \
    DB_PATH=/data/bili.db \
    TZ=Asia/Shanghai \
    RUST_LOG=info

WORKDIR /data
VOLUME ["/data"]
EXPOSE 23386

USER nonroot:nonroot

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["/usr/local/bin/bili-routine-rs", "--healthcheck"]

ENTRYPOINT ["/usr/local/bin/bili-routine-rs"]
