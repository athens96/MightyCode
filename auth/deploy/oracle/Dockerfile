# syntax=docker/dockerfile:1
FROM node:24-bookworm-slim AS build
WORKDIR /repo/web
COPY web/package*.json ./
RUN npm ci --ignore-scripts --no-audit --no-fund
COPY web/ ./
COPY locales/ ../locales/
COPY native/windows/web/package.json ../native/windows/web/package.json
COPY native/windows/web/src/i18n/browser.ts ../native/windows/web/src/i18n/browser.ts
COPY native/windows/web/src/icons/ ../native/windows/web/src/icons/
COPY native/windows/web/src/assets/app-icon.png ../native/windows/web/src/assets/app-icon.png
COPY native/licenses/lucide-LICENSE ../native/licenses/lucide-LICENSE
COPY native/contracts/fixtures/web-0.9.json ../native/contracts/fixtures/web-0.9.json
COPY mobile/src/api/ ../mobile/src/api/
ARG MIGHTY_WEB_BUILD
RUN npm run build

FROM caddy:2.11.9-alpine AS site
COPY --from=build /repo/web/dist/ /srv/
COPY auth/deploy/oracle/Caddyfile /etc/caddy/Caddyfile

FROM node:24-bookworm-slim AS auth
WORKDIR /app
COPY auth/package*.json ./
RUN npm ci --omit=dev --ignore-scripts --no-audit --no-fund
COPY auth/src/ ./src/
USER node
CMD ["node", "src/main.ts"]
