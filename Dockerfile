# Multi-stage hardened build for Media Catalog v2.0 (Rust)
# Runtime image contains only Debian slim + ca-certificates + gosu + single static-linked Rust binary.

FROM rust:1-bookworm AS builder

WORKDIR /src

# Copy workspace manifests, crates and embedded assets
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY assets ./assets

# Build mc-server in release mode (SQLite bundled + rustls-tls, no system OpenSSL)
RUN cargo build --release --locked -p mc-server \
    && strip /src/target/release/mc-server

FROM debian:bookworm-slim

ENV TZ=Europe/Madrid \
    DB_PATH=/data/media.db \
    BACKUPS_DIR=/data/backups \
    HOST=0.0.0.0 \
    PORT=8000

RUN mkdir -p /data/backups /data/covers \
    && useradd --system --no-create-home --uid 1000 appuser \
    && chown -R appuser:appuser /data \
    && apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates gosu \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /src/target/release/mc-server /usr/local/bin/mc-server
COPY docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh
RUN chmod +x /usr/local/bin/docker-entrypoint.sh /usr/local/bin/mc-server

VOLUME ["/data"]

EXPOSE 8000

HEALTHCHECK --interval=60s --timeout=5s --start-period=15s --retries=3 \
    CMD ["/usr/local/bin/mc-server", "--healthcheck"]

ENTRYPOINT ["docker-entrypoint.sh"]
CMD ["mc-server"]
