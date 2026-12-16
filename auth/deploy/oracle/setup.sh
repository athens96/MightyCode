#!/usr/bin/env bash
# Run on the dedicated Ubuntu server from a reviewed release checkout.
set -euo pipefail
umask 077
cd "$(dirname "$0")"
fail() { printf '%s\n' "$1" >&2; exit 1; }
[[ $EUID == 0 ]] || fail "Run setup as root on the dedicated VM."
[[ ${WEB_HOST:-} =~ ^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$ ]] || fail "Set WEB_HOST to the dedicated DNS name."
[[ ${RELEASE:-} =~ ^[a-z0-9][a-z0-9_.-]{0,62}$ ]] || fail "Set RELEASE to the reviewed build ID."
action=${1:-deploy}
case "$action" in deploy|rollback|backup|check) ;; *) fail "Use deploy, rollback, backup or check.";; esac
root=/var/lib/mighty-web
if [[ $action == deploy ]]; then
    if ! docker compose version >/dev/null 2>&1; then
        apt-get update
        apt-get install -y docker.io docker-compose-v2 openssl curl
        systemctl enable --now docker
    fi
    install -d -m 0700 "$root"
    if [[ ! -f $root/domain ]]; then printf '%s\n' "$WEB_HOST" > "$root/domain"; fi
    [[ $(cat "$root/domain") == "$WEB_HOST" ]] || fail "The passkey domain is already pinned."
    install -d -m 0700 -o 1000 -g 1000 "$root/db" "$root/backups"
    if [[ ! -f $root/signing.pem ]]; then
        [[ ! -f $root/db/account.sqlite ]] || fail "Restore the signing key before starting an existing database."
        openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:prime256v1 -out "$root/signing.new"
        chown 1000:1000 "$root/signing.new"
        mv "$root/signing.new" "$root/signing.pem"
    fi
    # Oracle's Ubuntu images can have a final REJECT in INPUT. Retain the platform rules.
    for port in 80 443; do
        iptables -C INPUT -p tcp --dport "$port" -j ACCEPT 2>/dev/null ||
          iptables -I INPUT -p tcp --dport "$port" -j ACCEPT
    done
    if command -v netfilter-persistent >/dev/null; then netfilter-persistent save; fi
fi
[[ -r $root/domain && $(cat "$root/domain") == "$WEB_HOST" ]] || fail "Unknown passkey domain."
compose() { docker compose -f compose.yaml "$@"; }
compose config --quiet
if [[ $action == backup ]]; then
    compose run --rm --no-deps --pull never -v "$root/backups:/backups" auth node src/snapshot.ts backup /data/account.sqlite "/backups/$(date -u +%Y%m%dT%H%M%SZ).sqlite"
    exit
fi
if [[ $action == deploy ]]; then
    if ! docker image inspect "mighty-auth:$RELEASE" "mighty-web:$RELEASE" >/dev/null 2>&1; then
        compose build
    fi
fi
if [[ $action == deploy || $action == rollback ]]; then
    if [[ -s $root/db/account.sqlite ]]; then
        compose run --rm --no-deps --pull never -v "$root/backups:/backups" auth node src/snapshot.ts backup /data/account.sqlite "/backups/before-$(date -u +%Y%m%dT%H%M%SZ).sqlite"
    fi
    compose up -d --no-build --pull never --wait --wait-timeout 120
fi
curl -fsS --max-time 10 --retry 4 --retry-all-errors "https://$WEB_HOST/healthz" | grep -q '"ok":true'
curl -fsSI --max-time 10 "https://$WEB_HOST/" | tr -d '\r' | grep -Fi "X-Mighty-Build: $RELEASE"
