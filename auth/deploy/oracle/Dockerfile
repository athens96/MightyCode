# syntax=docker/dockerfile:1
FROM node:24-bookworm-slim AS build
WORKDIR /repo/web
COPY scripts/install-web.mjs ../scripts/
COPY web/package-lock.json ./
RUN node ../scripts/install-web.mjs web
COPY native/windows/web/package.json native/windows/web/package-lock.json ../native/windows/web/
RUN cd ../native/windows/web && npm ci --ignore-scripts --no-audit --no-fund
COPY web/ ./
COPY VERSION ../VERSION
COPY locales/ ../locales/
COPY native/windows/web/src/ ../native/windows/web/src/
COPY native/licenses/lucide-LICENSE ../native/licenses/lucide-LICENSE
COPY native/contracts/fixtures/ ../native/contracts/fixtures/
COPY mobile/src/api/ ../mobile/src/api/
COPY mobile/src/lib/ ../mobile/src/lib/
ARG MIGHTY_WEB_BUILD
RUN node_modules/.bin/tsc --noEmit && node_modules/.bin/vite build

FROM caddy:2.11.9-alpine AS site
COPY --from=build /repo/web/dist/ /srv/
COPY auth/deploy/oracle/Caddyfile /etc/caddy/Caddyfile

FROM rust:1.100.0-bookworm AS server
WORKDIR /repo/auth
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*
COPY auth/Cargo.toml auth/Cargo.lock ./
COPY auth/src/ ./src/
RUN cargo build --locked --release --bins

FROM debian:bookworm-slim AS auth
WORKDIR /app
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl libssl3 && rm -rf /var/lib/apt/lists/*
COPY --from=server /repo/auth/target/release/mighty-code-auth /repo/auth/target/release/mighty-code-backup ./
# Keep the original volume owner for existing accounts and signing keys.
USER 1000:1000
RUN ./mighty-code-auth --version && ./mighty-code-backup --version
CMD ["/app/mighty-code-auth"]
