#!/usr/bin/env bash
# Mighty Code 웹(브라우저 화면 + 계정 서버)을 https://mightycode.duckdns.org 에 올린다.
# MightyTrade·MightyWork 와 같은 VM, 같은 방식(nginx + systemd + certbot)이다. 값은 auth/deploy/vm/app.conf 에 있다.
#
#   scripts/deploy-web.sh             업데이트: 로컬에서 웹 빌드 → 웹·계정 서버 업로드 → DB 백업 → 재시작 → verify
#   scripts/deploy-web.sh setup       처음 설치 (여러 번 실행해도 안전): 패키지·Node 24·서비스 사용자·서명 키·systemd·nginx·HTTPS 후 업데이트
#   scripts/deploy-web.sh status      서비스 상태, 올라간 빌드, /healthz
#   scripts/deploy-web.sh logs [N]    계정 서버 로그 마지막 N줄 (기본 100)
#   scripts/deploy-web.sh backup      계정 DB 스냅샷 하나 더 (매일 04:30 UTC 에는 타이머가 만든다)
#   scripts/deploy-web.sh verify      공개 주소의 헤더·API 를 auth/deploy/oracle/verify.mjs 로 검사
#   scripts/deploy-web.sh rollback    직전 웹 빌드·계정 서버와 맞바꾼다 (DB 는 그대로, 먼저 백업; 다시 실행하면 원래대로)
#   scripts/deploy-web.sh site        이 사이트의 nginx 파일만 최신으로 고친다 (nginx-site-patch.py, 여러 번 실행해도 안전)
#   scripts/deploy-web.sh google FILE Google Cloud Console 에서 받은 OAuth 클라이언트 JSON 을 올리고 재시작 (구글 로그인 켜기)
#   scripts/deploy-web.sh admins [EMAIL...]  관리자 이메일 목록을 바꾸고 재시작. 이메일 없이 실행하면 지금 목록을 보인다
#
# 접속 정보: auth/deploy/vm/.env.deploy (git 제외). 없으면 같은 VM 을 쓰는 ~/MightyTrade/deploy/.env.deploy.
#   DEPLOY_HOST=ubuntu@1.2.3.4
#   DEPLOY_KEY=~/.ssh/oci-free
# 커밋 안 된 웹·계정 서버 변경이 있으면 멈춘다. DEPLOY_DIRTY=1 이면 빌드 번호에 -dirty 를 붙여 올린다.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
KIT=auth/deploy/vm
# shellcheck source=/dev/null
. "$KIT/app.conf"

read_deploy_env() { # 접속 정보 두 줄만 읽는다 (파일을 실행하지 않는다)
  local file="$1" key value
  while IFS='=' read -r key value; do
    value="${value%\"}"; value="${value#\"}"; value="${value%\'}"; value="${value#\'}"
    case "$key" in
      DEPLOY_HOST) DEPLOY_HOST="${DEPLOY_HOST:-$value}" ;;
      DEPLOY_KEY) DEPLOY_KEY="${DEPLOY_KEY:-$value}" ;;
    esac
  done < <(grep -E '^(DEPLOY_HOST|DEPLOY_KEY)=' "$file" || true)
}
for env_file in "$KIT/.env.deploy" "$HOME/MightyTrade/deploy/.env.deploy"; do
  if [ -f "$env_file" ]; then read_deploy_env "$env_file"; break; fi
done
: "${DEPLOY_HOST:?DEPLOY_HOST 가 없습니다 ($KIT/.env.deploy)}"
DEPLOY_KEY="${DEPLOY_KEY:-$HOME/.ssh/oci-free}"
DEPLOY_KEY="${DEPLOY_KEY/#\~/$HOME}"
SSH_OPTS=(-i "$DEPLOY_KEY" -o BatchMode=yes -o ConnectTimeout=15)
SSH=(ssh "${SSH_OPTS[@]}" "$DEPLOY_HOST")
RSYNC=(rsync -az --delete -e "ssh ${SSH_OPTS[*]}")
URL="https://$DOMAIN"

say() { printf '\n== %s\n' "$*"; }
die() { printf '! %s\n' "$*" >&2; exit 1; }

# 원격에서 bash 로 실행: 설정 값 + 아래 remote_* 함수 + 넘겨준 본문
remote() {
  local vars="" v
  for v in APP APP_DIR APP_USER DOMAIN SERVICE PORT NODE_MAJOR NODE_MIN RELEASE; do
    vars+="$(printf '%s=%q' "$v" "${!v-}")"$'\n'
  done
  { echo "set -euo pipefail"; printf '%s' "$vars"
    declare -F | awk '$3 ~ /^remote_/ {print $3}' | while read -r f; do declare -f "$f"; done
    cat; } | "${SSH[@]}" bash -s
}

remote_node() { # Node 24 를 $APP_DIR/node 에 둔다. 시스템 node 는 건드리지 않는다.
  local arch have base tmp file
  case "$(uname -m)" in aarch64) arch=arm64 ;; x86_64) arch=x64 ;; *) echo "! 지원하지 않는 CPU: $(uname -m)" >&2; exit 1 ;; esac
  if [ -x "$APP_DIR/node/bin/node" ]; then
    have="$("$APP_DIR/node/bin/node" -p process.versions.node)"
    if [ "${have%%.*}" = "$NODE_MAJOR" ] && [ "$(printf '%s\n%s\n' "$NODE_MIN" "$have" | sort -V | head -1)" = "$NODE_MIN" ]; then
      echo "node $have"; return
    fi
  fi
  base="https://nodejs.org/dist/latest-v$NODE_MAJOR.x"
  tmp="$(mktemp -d)"
  curl -fsSL --proto '=https' "$base/SHASUMS256.txt" -o "$tmp/SHASUMS256.txt"
  file="$(awk -v suffix="-linux-$arch.tar.xz" '{ if (substr($2, length($2) - length(suffix) + 1) == suffix && $2 ~ /^node-v[0-9.]+-/) print $2 }' "$tmp/SHASUMS256.txt")"
  [ -n "$file" ] || { echo "! $base 에 linux-$arch 빌드가 없습니다" >&2; exit 1; }
  curl -fsSL --proto '=https' "$base/$file" -o "$tmp/$file"
  (cd "$tmp" && grep -E "  $file\$" SHASUMS256.txt | sha256sum -c --quiet -)
  mkdir "$tmp/node" && tar -xJf "$tmp/$file" -C "$tmp/node" --strip-components=1
  have="$("$tmp/node/bin/node" -p process.versions.node)"
  [ "$(printf '%s\n%s\n' "$NODE_MIN" "$have" | sort -V | head -1)" = "$NODE_MIN" ] || { echo "! node $have < $NODE_MIN" >&2; exit 1; }
  rm -rf "$APP_DIR/node.prev"; [ -d "$APP_DIR/node" ] && mv "$APP_DIR/node" "$APP_DIR/node.prev"
  mv "$tmp/node" "$APP_DIR/node"; chmod -R a+rX "$APP_DIR/node"; rm -rf "$tmp"
  echo "node $have ($file, SHA-256 확인)"
}

remote_units() { # 렌더한 unit 이 바뀌었으면 설치한다
  local f changed=""
  for f in "$SERVICE.service" mighty-code-backup.service mighty-code-backup.timer; do
    if ! sudo cmp -s "$APP_DIR/stage/kit/$f" "/etc/systemd/system/$f"; then
      sudo install -m 644 "$APP_DIR/stage/kit/$f" "/etc/systemd/system/$f"; changed=1
    fi
  done
  [ -z "$changed" ] || sudo systemctl daemon-reload
}

remote_headers() { # 빌드 번호와 보안 헤더 (매 업데이트)
  sudo install -m 644 "$APP_DIR/stage/kit/nginx-headers.conf" "/etc/nginx/snippets/$APP.conf"
  sudo nginx -t -q && sudo systemctl reload nginx
}

remote_site() { # 이 사이트 파일만 고친다: 모든 server 에 server_tokens off, /api/ 의 413 을 JSON 으로 (MC-512)
  local site="/etc/nginx/sites-available/$APP" keep result
  sudo test -f "$site" || { echo "! $site 가 없습니다. 먼저 setup 을 실행하세요." >&2; exit 1; }
  keep="$(mktemp)"
  sudo cp "$site" "$keep"
  # 모르는 모양의 파일이면 고치지 않고 멈춘다 (set -e)
  result="$(sudo python3 "$APP_DIR/stage/kit/nginx-site-patch.py" "$site" "$APP")"
  if [ "$result" = changed ]; then
    if ! sudo nginx -t -q; then
      sudo cp "$keep" "$site"; rm -f "$keep"
      echo "! 고친 $site 를 nginx 가 받지 않아 되돌렸습니다" >&2; exit 1
    fi
    sudo systemctl reload nginx
    echo "nginx: $site 를 고쳤습니다 (이전 파일: $keep)"
  else
    rm -f "$keep"
    echo "nginx: $site 는 이미 최신입니다"
  fi
}

remote_backup() { # 서비스와 같은 사용자로 스냅샷 하나
  if sudo test -f "$APP_DIR/data/account.sqlite"; then
    sudo systemctl start mighty-code-backup.service
    sudo ls -1t "$APP_DIR/backups" | head -1 | sed 's/^/backup: /'
  else
    echo "backup: DB 가 아직 없습니다"
  fi
}

remote_wait() { # 재시작한 서비스가 /healthz 에 답할 때까지
  local i
  for i in $(seq 1 20); do
    if curl -fsS --max-time 2 "http://127.0.0.1:$PORT/healthz" >/dev/null 2>&1; then
      systemctl is-active "$SERVICE"; return
    fi
    sleep 1
  done
  sudo journalctl -u "$SERVICE" -n 30 --no-pager >&2
  echo "! $SERVICE 가 127.0.0.1:$PORT/healthz 에 답하지 않습니다" >&2
  exit 1
}

render() { # app.conf 값을 넣은 설치 파일을 $1 폴더에 만든다
  local out="$1" f
  mkdir -p "$out"
  for f in "$SERVICE.service" mighty-code-backup.service mighty-code-backup.timer nginx-site.conf nginx-headers.conf \
    nginx-site-patch.py; do
    sed -e "s|{{APP}}|$APP|g" -e "s|{{APP_DIR}}|$APP_DIR|g" -e "s|{{APP_USER}}|$APP_USER|g" \
      -e "s|{{DOMAIN}}|$DOMAIN|g" -e "s|{{PORT}}|$PORT|g" -e "s|{{RELAY}}|$RELAY|g" \
      -e "s|{{BACKUP_DAYS}}|$BACKUP_DAYS|g" -e "s|{{RELEASE}}|$RELEASE|g" "$KIT/$f" > "$out/$f"
    if grep -q '{{' "$out/$f"; then die "$f 에 채우지 않은 값이 있습니다"; fi
  done
}

release_id() {
  local inputs=(web auth locales native/windows/web/src mobile/src/api native/contracts scripts/install-web.mjs)
  RELEASE="$(git rev-parse --short=12 HEAD)"
  if [ -n "$(git status --porcelain --untracked-files=no -- "${inputs[@]}")" ]; then
    [ "${DEPLOY_DIRTY:-}" = 1 ] || die "커밋 안 된 웹·계정 서버 변경이 있습니다. 커밋하거나 DEPLOY_DIRTY=1 로 실행하세요."
    RELEASE="$RELEASE-dirty"
  fi
  [[ "$RELEASE" =~ ^[a-z0-9][a-z0-9._-]{0,62}$ ]] || die "빌드 번호 형식: $RELEASE"
  grep -q "'$RELAY'" web/src/protocol.ts || die "web/src/protocol.ts 의 릴레이가 app.conf 의 RELAY($RELAY)와 다릅니다"
  # 빌드가 다른 릴레이를 넣으면 페이지의 CSP(connect-src = RELAY)가 그 연결을 막는다
  if [ -n "${VITE_MIGHTY_RELAY:-}" ] && [ "$VITE_MIGHTY_RELAY" != "$RELAY" ]; then
    die "VITE_MIGHTY_RELAY($VITE_MIGHTY_RELAY)가 app.conf 의 RELAY($RELAY)와 다릅니다"
  fi
  if grep -qs '^[[:space:]]*VITE_MIGHTY_RELAY' web/.env web/.env.*; then die "web/.env* 에 VITE_MIGHTY_RELAY 가 있습니다: 배포는 app.conf 의 RELAY 만 씁니다"; fi
}

build_web() {
  say "웹 빌드 ($RELEASE)"
  [ -x web/node_modules/.bin/vite ] || node scripts/install-web.mjs web
  # 흐름 보기는 데스크톱 페이지의 컴포넌트를 그대로 쓰므로, 그 패키지도 있어야 한다 (MC-503)
  [ -d native/windows/web/node_modules ] || (cd native/windows/web && npm ci --ignore-scripts --no-audit --no-fund)
  (cd web && node_modules/.bin/tsc --noEmit && MIGHTY_WEB_BUILD="$RELEASE" node_modules/.bin/vite build --logLevel warn)
  [ -f web/dist/index.html ] || die "web/dist/index.html 이 없습니다"
  if find web/dist -name '*.map' | grep -q .; then die "web/dist 에 소스맵이 있습니다"; fi
}

# macOS 의 rsync(openrsync)에는 --chmod 가 없어, 올린 뒤 서버에서 권한을 맞춘다 (폴더 755, 파일 644)
stage_modes() {
  "${SSH[@]}" "chmod -R u=rwX,go=rX $APP_DIR/stage"
}

upload() {
  local kit
  kit="$(mktemp -d)"
  render "$kit"
  say "업로드"
  "${SSH[@]}" "mkdir -p $APP_DIR/stage/web $APP_DIR/stage/auth $APP_DIR/stage/scripts $APP_DIR/stage/kit"
  "${RSYNC[@]}" web/dist/ "$DEPLOY_HOST:$APP_DIR/stage/web/"
  "${RSYNC[@]}" --exclude node_modules auth/src auth/package-lock.json "$DEPLOY_HOST:$APP_DIR/stage/auth/"
  "${RSYNC[@]}" scripts/install-web.mjs "$DEPLOY_HOST:$APP_DIR/stage/scripts/"
  "${RSYNC[@]}" "$kit/" "$DEPLOY_HOST:$APP_DIR/stage/kit/"
  rm -rf "$kit"
  stage_modes
}

verify() {
  say "공개 주소 검사 ($URL, $1)"
  node auth/deploy/oracle/verify.mjs "$URL" "$1"
}

cmd_update() {
  release_id
  build_web
  upload
  say "계정 서버 설치와 재시작"
  remote <<'EOF'
cd "$APP_DIR"
# 계정 서버: lockfile 그대로 운영 의존성만 설치한 뒤 바꾼다
PATH="$APP_DIR/node/bin:$PATH" node stage/scripts/install-web.mjs auth --omit=dev >/dev/null
chmod -R a+rX stage/auth
remote_backup
rm -rf auth.prev web/dist.prev
[ -d auth ] && mv auth auth.prev
cp -a stage/auth auth
mkdir -p web
[ -d web/dist ] && mv web/dist web/dist.prev
cp -a stage/web web/dist
[ -f release ] && mv release release.prev
echo "$RELEASE" > release
remote_units
sudo systemctl enable -q "$SERVICE" mighty-code-backup.timer
sudo systemctl start mighty-code-backup.timer
sudo systemctl restart "$SERVICE"
remote_wait
remote_headers
echo "release $RELEASE"
EOF
  verify "$RELEASE"
}

cmd_setup() {
  say "서버 준비 ($APP → $DOMAIN, 127.0.0.1:$PORT)"
  remote <<'EOF'
need=""
for p in nginx certbot python3-certbot-nginx rsync curl openssl xz-utils; do dpkg -s "$p" >/dev/null 2>&1 || need+=" $p"; done
if [ -n "$need" ]; then echo "apt:$need"; sudo apt-get update -qq && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq $need; fi

id -u "$APP_USER" >/dev/null 2>&1 || sudo useradd --system --home-dir /nonexistent --no-create-home --shell /usr/sbin/nologin "$APP_USER"
sudo mkdir -p "$APP_DIR" && sudo chown "$(id -un):$(id -gn)" "$APP_DIR" && chmod 755 "$APP_DIR"
mkdir -p "$APP_DIR/stage" "$APP_DIR/web"
for d in data backups; do
  sudo install -d -m 700 -o "$APP_USER" -g "$APP_USER" "$APP_DIR/$d"
done
remote_node

# 서명 키: 처음에만 만든다. DB 가 있는데 키가 없으면 새 키로 덮지 않는다 (연결된 컴퓨터가 모두 거부한다).
if ! sudo test -f "$APP_DIR/data/signing.pem"; then
  if sudo test -f "$APP_DIR/data/account.sqlite"; then
    echo "! account.sqlite 는 있는데 signing.pem 이 없습니다. 키를 되찾거나 docs/web-oracle.md 의 키 교체 절차를 따르세요." >&2; exit 1
  fi
  sudo -u "$APP_USER" sh -c "umask 077; openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:prime256v1 -out '$APP_DIR/data/signing.pem'"
  echo "서명 키를 만들었습니다 (P-256, $APP_DIR/data/signing.pem, 600)"
fi

if ! systemctl is-active -q "$SERVICE" && ss -ltnH "sport = :$PORT" | grep -q .; then
  echo "! 127.0.0.1:$PORT 를 다른 프로그램이 쓰고 있습니다. auth/deploy/vm/app.conf 의 PORT 를 바꾸세요." >&2; exit 1
fi
EOF
  RELEASE=setup
  local kit
  kit="$(mktemp -d)"
  render "$kit"
  "${SSH[@]}" "mkdir -p $APP_DIR/stage/kit"
  "${RSYNC[@]}" "$kit/" "$DEPLOY_HOST:$APP_DIR/stage/kit/"
  rm -rf "$kit"
  stage_modes
  remote <<'EOF'
cd "$APP_DIR"
remote_units
# nginx: 헤더 조각은 매번, 사이트 파일은 처음에만 (이후에는 certbot 이 고친 파일을 그대로 둔다)
sudo install -m 644 stage/kit/nginx-headers.conf "/etc/nginx/snippets/$APP.conf"
site="/etc/nginx/sites-available/$APP"
if [ ! -f "$site" ]; then
  sudo install -m 644 stage/kit/nginx-site.conf "$site" && sudo ln -sf "$site" "/etc/nginx/sites-enabled/$APP"
  echo "nginx: $site"
fi
sudo nginx -t -q && sudo systemctl reload nginx
if ! sudo test -d "/etc/letsencrypt/live/$DOMAIN"; then
  sudo certbot --nginx -d "$DOMAIN" --redirect --non-interactive --agree-tos --register-unsafely-without-email
fi
# certbot 이 만든 80 번 server 까지 포함해, 사이트 파일이 처음 뒤에 바뀐 내용을 받는다
remote_site
EOF
  cmd_update
}

cmd_site() { # 사이트 파일 고치기만 (MC-512). 헤더 조각은 다음 업데이트 때 바뀐다.
  RELEASE=site
  local kit
  kit="$(mktemp -d)"
  render "$kit"
  "${SSH[@]}" "mkdir -p $APP_DIR/stage/kit"
  "${RSYNC[@]}" "$kit/" "$DEPLOY_HOST:$APP_DIR/stage/kit/"
  rm -rf "$kit"
  stage_modes
  remote <<'EOF'
remote_site
EOF
}

cmd_status() {
  remote <<'EOF'
systemctl --no-pager --lines=0 status "$SERVICE" | head -5
systemctl --no-pager list-timers mighty-code-backup.timer | head -2
grep -o 'X-Mighty-Build "[^"]*"' "/etc/nginx/snippets/$APP.conf" || true
sudo ls -1t "$APP_DIR/backups" 2>/dev/null | head -3 | sed 's/^/backup: /'
sudo journalctl -u "$SERVICE" -n 200 --no-pager -o cat | grep 'google sign-in' | tail -1 || true
EOF
  local code
  code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 15 "$URL/healthz" || true)
  echo "== $URL/healthz -> $code (기대값 200)"
  [ "$code" = 200 ]
}

cmd_logs() {
  local n="${1:-100}"
  [[ "$n" =~ ^[0-9]+$ ]] || die "줄 수는 숫자로: $n"
  "${SSH[@]}" "sudo journalctl -u $SERVICE -n $n --no-pager"
}

cmd_backup() {
  remote <<'EOF'
remote_backup
EOF
}

cmd_verify() {
  local release
  release="$(curl -fsS -o /dev/null -D - --max-time 15 "$URL/" | awk -F': ' 'tolower($1) == "x-mighty-build" {gsub(/\r/, "", $2); print $2}')"
  [ -n "$release" ] || die "$URL/ 에 X-Mighty-Build 가 없습니다"
  verify "$release"
}

cmd_rollback() { # 한 번 더 실행하면 다시 앞으로 간다 (현재 ↔ 직전)
  remote <<'EOF'
cd "$APP_DIR"
[ -d auth.prev ] && [ -d web/dist.prev ] && [ -f release.prev ] || { echo "! 되돌릴 직전 빌드가 없습니다" >&2; exit 1; }
prev="$(cat release.prev)"
[[ "$prev" =~ ^[a-z0-9][a-z0-9._-]{0,62}$ ]] || { echo "! release.prev 형식: $prev" >&2; exit 1; }
remote_backup
mv auth auth.swap && mv auth.prev auth && mv auth.swap auth.prev
mv web/dist web/dist.swap && mv web/dist.prev web/dist && mv web/dist.swap web/dist.prev
mv release release.swap && mv release.prev release && mv release.swap release.prev
sudo systemctl restart "$SERVICE"
remote_wait
sudo sed -i -E "s/X-Mighty-Build \"[^\"]*\"/X-Mighty-Build \"$prev\"/" "/etc/nginx/snippets/$APP.conf"
sudo nginx -t -q && sudo systemctl reload nginx
echo "release $prev"
EOF
  cmd_verify
}

remote_restart() { # 새 unit(MC-509 환경 변수)이 깔린 뒤에만: 아니면 업데이트를 먼저
  grep -q MC_GOOGLE_CLIENT "/etc/systemd/system/$SERVICE.service" || { echo "! 서버의 $SERVICE 가 예전 것입니다. 먼저 scripts/deploy-web.sh 로 업데이트하세요." >&2; exit 1; }
  sudo systemctl restart "$SERVICE"
  remote_wait
  sudo journalctl -u "$SERVICE" -n 20 --no-pager -o cat | grep 'google sign-in' | tail -1 || true
}

# $APP_DIR/data/$1 을 서비스 사용자 소유 600 으로, 표준 입력에서 받아 바꿔 넣는다 (내용은 화면·로그에 남기지 않는다)
put_data() {
  "${SSH[@]}" "sudo -u $APP_USER sh -c 'umask 077; cat > $APP_DIR/data/$1.tmp && mv $APP_DIR/data/$1.tmp $APP_DIR/data/$1'"
}

cmd_google() { # 구글 로그인 (MC-509): 클라이언트 파일 하나를 서버에만 둔다. 저장소에는 넣지 않는다.
  local file="${1:-}" callback="$URL/api/google/callback"
  [ -n "$file" ] && [ -f "$file" ] || die "사용법: scripts/deploy-web.sh google <Google Cloud Console 에서 받은 client_secret_….json>"
  [ -d auth/node_modules/zod ] || node scripts/install-web.mjs auth
  # 모양과 리디렉션 URI 만 확인한다. 값은 출력하지 않는다.
  # 오류 문구에 파일 내용이 섞이지 않도록 정해진 문장만 출력한다.
  node --input-type=module -e "
    import { readFileSync } from 'node:fs'
    import { readGoogleClient } from './auth/src/google.ts'
    let uris
    try {
      const text = readFileSync(process.argv[1], 'utf8')
      readGoogleClient(text)
      uris = JSON.parse(text).web?.redirect_uris
    } catch {
      console.error('! client_id·client_secret 이 있는 웹 애플리케이션 유형의 JSON 이 아닙니다')
      process.exit(1)
    }
    if (Array.isArray(uris) && !uris.includes(process.argv[2])) {
      console.error('! 이 클라이언트의 승인된 리디렉션 URI 에 ' + process.argv[2] + ' 가 없습니다')
      process.exit(1)
    }" "$file" "$callback" || die "Google OAuth 클라이언트 파일을 올리지 않았습니다"
  say "구글 로그인 클라이언트 올리기 ($DOMAIN)"
  put_data google-oauth.json < "$file"
  remote <<'EOF'
remote_restart
EOF
}

cmd_admins() { # 관리자 (MC-509): 이 목록의 이메일로 구글 로그인한 계정이 관리자다. 저장소에는 넣지 않는다.
  local email list=""
  if [ "$#" -eq 0 ]; then
    "${SSH[@]}" "sudo test -f $APP_DIR/data/admins && sudo cat $APP_DIR/data/admins || echo '(관리자 없음)'"
    return
  fi
  for email in "$@"; do
    email="$(printf '%s' "$email" | tr '[:upper:]' '[:lower:]')"
    [[ "$email" =~ ^[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}$ ]] || die "이메일 형식이 아닙니다: $email"
    list+="$email"$'\n'
  done
  say "관리자 $#명 ($DOMAIN)"
  printf '%s' "$list" | put_data admins
  remote <<'EOF'
remote_restart
EOF
}

case "${1:-update}" in
  update) cmd_update ;;
  setup) cmd_setup ;;
  status) cmd_status ;;
  logs) shift; cmd_logs "$@" ;;
  backup) cmd_backup ;;
  verify) cmd_verify ;;
  rollback) cmd_rollback ;;
  site) cmd_site ;;
  google) shift; cmd_google "$@" ;;
  admins) shift; cmd_admins "$@" ;;
  *) sed -n '2,20p' "$0"; exit 2 ;;
esac
