# syntax=docker/dockerfile:1
FROM node:24-bookworm-slim AS build
WORKDIR /repo/web
COPY scripts/install-web.mjs ../scripts/
COPY web/package-lock.json ./
RUN node ../scripts/install-web.mjs web
COPY web/ ./
COPY VERSION ../VERSION
COPY locales/ ../locales/
COPY native/windows/web/package.json ../native/windows/web/package.json
COPY native/windows/web/src/i18n/browser.ts ../native/windows/web/src/i18n/browser.ts
COPY native/windows/web/src/icons/ ../native/windows/web/src/icons/
COPY native/windows/web/src/assets/app-icon.png ../native/windows/web/src/assets/app-icon.png
COPY native/licenses/lucide-LICENSE ../native/licenses/lucide-LICENSE
COPY native/contracts/fixtures/web-0.9.json ../native/contracts/fixtures/web-0.9.json
COPY mobile/src/api/ ../mobile/src/api/
ARG MIGHTY_WEB_BUILD
RUN node_modules/.bin/tsc --noEmit && node_modules/.bin/vite build

FROM caddy:2.11.9-alpine AS site
COPY --from=build /repo/web/dist/ /srv/
COPY auth/deploy/oracle/Caddyfile /etc/caddy/Caddyfile

FROM node:24-bookworm-slim AS dependencies
WORKDIR /repo/auth
COPY scripts/install-web.mjs ../scripts/
COPY auth/package-lock.json ./
RUN node ../scripts/install-web.mjs auth --omit=dev

FROM node:24-bookworm-slim AS auth
WORKDIR /app
COPY --from=dependencies /repo/auth/node_modules/ ./node_modules/
COPY auth/src/ ./src/
USER node
CMD ["node", "src/main.ts"]
