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
ENV LOCO_ENV=production
EXPOSE 5150
USER 65532:65532
HEALTHCHECK --interval=15s --timeout=3s --start-period=10s \
    CMD curl -fsS "http://127.0.0.1:${PORT:-5150}/_readiness" || exit 1
ENTRYPOINT ["miniapp-hub"]
CMD ["start"]
