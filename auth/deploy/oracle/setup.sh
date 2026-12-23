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
fi
if [[ $action == deploy || $action == rollback ]]; then
    exec 9>/run/lock/mighty-web.lock
    flock -n 9 || fail "Another account server deployment is in progress."
fi
prepare_host() {
    install -d -m 0700 "$root"
    if [[ ! -f $root/domain ]]; then printf '%s\n' "$WEB_HOST" > "$root/domain"; fi
    [[ $(cat "$root/domain") == "$WEB_HOST" ]] || fail "The passkey domain is already pinned."
    install -d -m 0700 -o 1000 -g 1000 "$root/db" "$root/backups"
    if [[ $state == new ]]; then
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
}

files=(-f compose.yaml)
compose() { docker compose "${files[@]}" "$@"; }
compose config --quiet
state=existing
if [[ $action == deploy || $action == rollback ]]; then
    if [[ ! -f $root/db/account.sqlite || ! -s $root/db/account.sqlite ]]; then
        # An inactive container, a pinned domain, a key or old backups still indicate existing data.
        records=""
        if [[ -d $root ]]; then records="$(find "$root" -mindepth 1 -print -quit)"; fi
        containers="$(compose ps --all --quiet)"
        [[ $action == deploy && -z $records && -z $containers ]] ||
          fail "Missing or empty account database. Restore the database and signing key before switching."
        state=new
    fi
    if [[ $state == existing && ! -s $root/signing.pem ]]; then
        fail "Restore the existing signing key before switching."
    fi
fi
if [[ $state == existing ]]; then
    [[ -r $root/domain && $(cat "$root/domain") == "$WEB_HOST" ]] || fail "Unknown passkey domain."
fi
if [[ $action == deploy || $action == rollback ]]; then
    # Never rebuild a partial pair over a previously reviewed image.
    auth_id="$(docker image ls --quiet "mighty-auth:$RELEASE")"
    web_id="$(docker image ls --quiet "mighty-web:$RELEASE")"
    if [[ -z $auth_id && -z $web_id ]]; then
        [[ $action == deploy ]] || fail "Rollback requires both local images."
        compose build
    elif [[ -z $auth_id || -z $web_id ]]; then
        fail "Incomplete image pair. Restore both reviewed images or use a new release ID."
    fi
fi

# Always back up with a local Rust image, including when returning to a legacy service.
# The backup process gets no signing-key mount or network access.
snapshot() {
    local file
    file="$1$(date -u +%Y%m%dT%H%M%S%NZ).sqlite"
    docker run --rm --pull never --network none --read-only --user 1000:1000 \
      --cap-drop ALL --security-opt no-new-privileges \
      -v "$root/db:/data" -v "$root/backups:/backups" \
      "$image" /app/mighty-code-backup backup /data/account.sqlite "/backups/$file"
}

if [[ $action != check ]]; then
    cmd="$(docker image inspect -f '{{json .Config.Cmd}}' "mighty-auth:$RELEASE")"
    case "$cmd" in
        '["/app/mighty-code-auth"]')
            image="$(docker image inspect -f '{{.Id}}' "mighty-auth:$RELEASE")"
            ;;
        '["node","src/main.ts"]')
            [[ $action != deploy ]] || fail "A legacy release already has that ID. Use a new release ID."
            files+=(-f compose.legacy.yaml)
            compose config --quiet
            [[ -s $root/rust-image ]] || fail "No Rust backup image recorded. Use the previous release kit."
            image="$(cat "$root/rust-image")"
            # The recorded Rust release has widened the linking table. A Node build from before MC-510
            # cannot write it: its health check passes while every new computer fails (MC-520).
            if [[ $action == rollback ]]; then
                docker run --rm --pull never --network none --read-only --user 1000:1000 \
                  --cap-drop ALL --security-opt no-new-privileges "mighty-auth:$RELEASE" \
                  grep -rqsE 'INSERT INTO linking\([^)]*client[^)]*ticket' src ||
                  fail "되돌리지 않았습니다. 지금 서비스는 그대로 돌고 있습니다. $RELEASE 는 MC-510 이전 Node 서버라 새 컴퓨터 연결을 쓰지 못합니다. 그 뒤의 릴리스로 되돌리거나 고친 릴리스를 배포하세요."
            fi
            ;;
        *) fail "Unrecognized account server image." ;;
    esac
    [[ $image =~ ^sha256:[0-9a-f]{64}$ ]] || fail "Invalid local account server image ID."
fi
if [[ $action == backup ]]; then
    snapshot ""
    exit
fi
if [[ $action == deploy || $action == rollback ]]; then
    docker image inspect "mighty-web:$RELEASE" >/dev/null
    if [[ $action == deploy ]]; then prepare_host; fi
    if [[ $state == existing ]]; then snapshot before-; fi
    printf '%s\n' "$image" > "$root/rust-image.new"
    mv "$root/rust-image.new" "$root/rust-image"
    compose up -d --no-build --pull never --wait --wait-timeout 120
fi
curl -fsS --max-time 10 --retry 4 --retry-all-errors "https://$WEB_HOST/healthz" | grep -F '"ok":true' >/dev/null
curl -fsSI --max-time 10 "https://$WEB_HOST/" | tr -d '\r' | grep -Fxi "X-Mighty-Build: $RELEASE"
