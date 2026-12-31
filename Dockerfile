# The whole shop in one image: admin UI → program → small runtime with the PostgreSQL client for backups.
FROM node:22-trixie-slim AS ui
WORKDIR /ui
COPY admin-ui/package.json admin-ui/package-lock.json ./
RUN npm ci --ignore-scripts
COPY admin-ui/ ./
RUN npm run build

FROM rust:1.101-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml Cargo.toml Cargo.lock ./
COPY crates crates
COPY wit wit
COPY themes themes
COPY .sqlx .sqlx
COPY --from=ui /ui/dist admin-ui/dist
# Queries are checked against the descriptions in .sqlx, no database is needed.
ENV SQLX_OFFLINE=true
ARG RUSTCART_BUILD_VERSION
ARG RUSTCART_SIGNED_BY
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/target \
    CARGO_TARGET_DIR=/target cargo build --release --locked -p rustcart && cp /target/release/rustcart /rustcart

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl gnupg \
 && curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc | gpg --dearmor -o /usr/share/keyrings/pgdg.gpg \
 && echo "deb [signed-by=/usr/share/keyrings/pgdg.gpg] https://apt.postgresql.org/pub/repos/apt trixie-pgdg main" > /etc/apt/sources.list.d/pgdg.list \
 && apt-get update && apt-get install -y --no-install-recommends postgresql-client-18 \
 && apt-get purge -y gnupg && apt-get autoremove -y && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 10001 --home /data --shell /usr/sbin/nologin rustcart && install -d -o rustcart -g rustcart -m 700 /data
COPY --from=build /rustcart /usr/local/bin/rustcart
USER rustcart
VOLUME /data
ENV RUSTCART__DATA_DIR=/data
EXPOSE 8080
HEALTHCHECK --interval=10s --timeout=3s --start-period=60s CMD curl -fsS http://127.0.0.1:8080/health/ready || exit 1
ENTRYPOINT ["rustcart"]
CMD ["serve"]
