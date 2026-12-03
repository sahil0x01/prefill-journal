# syntax=docker/dockerfile:1

FROM rust:1.100.1-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY assets ./assets
COPY src ./src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked \
    && cp target/release/prefill-journal /usr/local/bin/prefill-journal

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 10001 app \
    && mkdir -p /app/outbox \
    && chown -R app:app /app
WORKDIR /app
COPY --from=builder /usr/local/bin/prefill-journal /usr/local/bin/prefill-journal
USER app
ENV HOST=0.0.0.0 PORT=3000
EXPOSE 3000
HEALTHCHECK --interval=5s --timeout=3s --start-period=10s --retries=12 \
    CMD curl -fsS http://127.0.0.1:3000/health || exit 1
CMD ["prefill-journal"]
