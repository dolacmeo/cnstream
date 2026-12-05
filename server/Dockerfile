# 多阶段构建：chef 规划依赖层 → release 构建 → 最小运行时（含 ffprobe，供 P3 抽帧探测）
FROM rust:1-slim-bookworm AS chef
# apt 与 crates.io 都走国内镜像站，构建不依赖代理（与运行阶段的 apt 镜像一致）
RUN sed -i 's|deb.debian.org|mirrors.ustc.edu.cn|g' /etc/apt/sources.list.d/debian.sources \
    && apt-get update && apt-get install -y --no-install-recommends build-essential pkg-config \
    && rm -rf /var/lib/apt/lists/*
RUN printf '[source.crates-io]\nreplace-with = "rsproxy-sparse"\n\n[source.rsproxy-sparse]\nregistry = "sparse+https://rsproxy.cn/index/"\n' > /usr/local/cargo/config.toml
# slim 镜像缺少编译 cargo-chef 与链接 C 代码所需的工具链
RUN cargo install cargo-chef --locked
WORKDIR /app

FROM chef AS planner
COPY server/ .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
# 只构建依赖层；源码变化不会让这一层失效
RUN cargo chef cook --release --recipe-path recipe.json --workspace
COPY server/ .
RUN cargo build --release --workspace --bin cnstream-server

FROM debian:bookworm-slim AS runtime
# apt 走国内镜像站（构建机在国内；RUN 步骤不依赖代理）
RUN sed -i 's|deb.debian.org|mirrors.ustc.edu.cn|g' /etc/apt/sources.list.d/debian.sources
RUN apt-get update \
    && apt-get install -y --no-install-recommends ffmpeg ca-certificates tini \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home /app cnstream
WORKDIR /app
COPY --from=builder /app/target/release/cnstream-server /usr/local/bin/cnstream-server
COPY --from=builder /app/Cargo.toml /app/Cargo.lock ./
COPY config/ ./config/
# state.db 等数据通过卷挂载（compose: ../data:/app/data），不打进镜像
RUN mkdir -p /app/cache && chown -R cnstream:cnstream /app
USER cnstream
EXPOSE 8931
ENV CNSTREAM_CONFIG=/app/config CNSTREAM_DATA=/app/data RUST_LOG=info
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s CMD ["cnstream-server", "healthcheck", "--base-url", "http://127.0.0.1:8931"]
ENTRYPOINT ["tini", "--", "cnstream-server"]
CMD ["--config", "/app/config", "--data", "/app/data", "serve", "--listen", "0.0.0.0:8931"]
