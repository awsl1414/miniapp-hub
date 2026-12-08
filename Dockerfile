FROM rust:1-trixie AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake \
    && rm -rf /var/lib/apt/lists/*
ENV TURBOJPEG_SOURCE=vendor TURBOJPEG_STATIC=1
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY migration ./migration
COPY src ./src
RUN cargo build --release --locked --bin miniapp_hub-cli

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=build /app/target/release/miniapp_hub-cli /usr/local/bin/miniapp-hub
COPY config/production.yaml config/scheduler.yaml ./config/
# 私有文件根的默认位置。`storage.path` 指向这里；部署方要映射宿主目录时
# 覆盖挂载点即可，容器用户的 uid/gid 用 compose 的 `user:` 指定。
# 必须连属主一起设：只 `mkdir` 会让 root 持有 700 目录，下面切到 65532 后反而写不进去。
RUN mkdir -p /app/private-files \
    && chown 65532:65532 /app/private-files \
    && chmod 700 /app/private-files
ENV LOCO_ENV=production
# Loco 的 scheduler 子命令不从 {env}.yaml 读调度段，只认 `--config` 或这个变量。
# 装进镜像，任何调用方都不用各自记得传。
ENV SCHEDULER_CONFIG=/app/config/scheduler.yaml
EXPOSE 5150
# 默认以非 root 运行。需要映射宿主目录时，用 compose 的 `user:` 覆盖成该目录的属主，
# 而不是在容器启动时改权限——那要 root 起容器再降权，会丢掉非 root 启动的保护。
USER 65532:65532
HEALTHCHECK --interval=15s --timeout=3s --start-period=10s \
    CMD curl -fsS "http://127.0.0.1:${PORT:-5150}/_readiness" || exit 1
ENTRYPOINT ["miniapp-hub"]
CMD ["start"]
