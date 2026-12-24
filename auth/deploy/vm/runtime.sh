# Sourced by scripts/deploy-web.sh. Only remote_* functions run on the VM.
remote_packages() {
  local p need=()
  for p in "$@"; do
    [ "$(dpkg-query -W -f='${Status}' "$p" 2>/dev/null)" = "install ok installed" ] || need+=("$p")
  done
  if [ "${#need[@]}" -ne 0 ]; then
    sudo apt-get update -qq
    sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq "${need[@]}"
  fi
}

# Install just the pinned build tools as the deployer. They live outside the service and its data.
remote_rust() {
  local target tmp component name prefix="$1"
  case "$(uname -m)" in
    aarch64|x86_64) target="$(uname -m)-unknown-linux-gnu" ;;
    *) echo "! 지원하지 않는 CPU: $(uname -m)" >&2; return 1 ;;
  esac
  if [ -f "$prefix/complete" ]; then return; fi
  tmp="$(mktemp -d "$APP_DIR/build/rust.XXXXXXXX")"
  (
    cd "$tmp" || exit 1
    for component in rustc rust-std cargo; do
      name="$component-$RUST_VERSION-$target"
      curl -fsSL --proto '=https' "https://static.rust-lang.org/dist/$name.tar.xz.sha256" -o "$name.sha256"
      curl -fsSL --proto '=https' "https://static.rust-lang.org/dist/$name.tar.xz" -o "$name.tar.xz"
      printf '%s  %s\n' "$(cut -d' ' -f1 "$name.sha256")" "$name.tar.xz" | sha256sum -c -
      tar -xJf "$name.tar.xz"
      "$name/install.sh" --disable-ldconfig --prefix="$prefix"
    done
    touch "$prefix/complete"
  )
  rm -rf "$tmp"
}

remote_build_auth() {
  local bins="$APP_DIR/stage/auth" rust="$APP_DIR/build/rust-$RUST_VERSION"
  if [ -f "$bins/Cargo.toml" ]; then
    remote_packages build-essential ca-certificates xz-utils
    install -d -m 700 "$APP_DIR/build"
    remote_rust "$rust"
    (
      cd "$bins" || exit 1
      export PATH="$rust/bin:$PATH" CARGO_HOME="$APP_DIR/build/cargo" CARGO_TARGET_DIR="$APP_DIR/build/target"
      # rsync preserves mtimes. Always rebuild this crate, even on an older checkout.
      cargo clean --locked --release --package mighty-code-auth
      cargo build --locked --release --bins --jobs 2
    )
    bins="$APP_DIR/build/target/release"
  fi
  install -d -m 755 "$APP_DIR/auth.next/units"
  install -m 755 "$bins/mighty-code-auth" "$bins/mighty-code-backup" "$APP_DIR/auth.next/"
  local f
  for f in "$SERVICE.service" mighty-code-backup.service mighty-code-backup.timer nginx-headers.conf; do
    install -m 644 "$APP_DIR/stage/kit/$f" "$APP_DIR/auth.next/units/$f"
  done
}

# Keep the active service pair, timer and build header with the release. The first upgrade
# from Node needs the exact installed files. Leave its interpreter and node_modules intact.
# Read the system files as root, write the release copies as the deployment user.
# shellcheck disable=SC2024
remote_capture_units() {
  local f
  if [ ! -d auth/units ]; then
    mkdir -p auth/units.next
    for f in "$SERVICE.service" mighty-code-backup.service mighty-code-backup.timer; do
      sudo cat "/etc/systemd/system/$f" > "auth/units.next/$f"
    done
    sudo cat "/etc/nginx/snippets/$APP.conf" > auth/units.next/nginx-headers.conf
    mv auth/units.next auth/units
  fi
}

# A stopped service can still own accounts. Only an empty installation may start without the DB.
remote_data_state() {
  local db="$APP_DIR/data/account.sqlite" key="$APP_DIR/data/signing.pem" path traces
  if sudo test -f "$db" && sudo test -s "$db"; then
    if ! sudo -u "$APP_USER" test -s "$key" || ! sudo -u "$APP_USER" test -r "$key"; then
      echo "! 기존 서명 키를 먼저 확인하세요" >&2
      return 1
    fi
    echo existing
    return
  fi
  # Left by a first install whose server never started: nothing but settings and the unused key may be there.
  if [ -e "$APP_DIR/.first-install" ] && [ ! -e "$APP_DIR/auth.prev" ]; then
    traces="$(sudo find "$APP_DIR/data" "$APP_DIR/backups" -mindepth 1 ! -path "$db" ! -path "$key" \
      ! -path "$APP_DIR/data/google-oauth.json" ! -path "$APP_DIR/data/admins" -print -quit)" || return 1
    if [ -z "$traces" ]; then echo new; return; fi
  fi
  traces="$(sudo find "$APP_DIR/data" "$APP_DIR/backups" -mindepth 1 -print -quit)" || return 1
  for path in auth auth.prev web/dist web/dist.prev release release.prev node/bin/node; do
    if [ -e "$APP_DIR/$path" ]; then traces=existing; break; fi
  done
  if [ -n "$traces" ] || sudo test -e "/etc/systemd/system/$SERVICE.service"; then
    echo "! 기존 설치의 account.sqlite 가 없거나 비어 있습니다. DB와 서명 키를 복구하세요." >&2
    return 1
  fi
  echo new
}

remote_create_key() {
  sudo -u "$APP_USER" sh -c 'umask 077; set -C; openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:prime256v1 > "$1"' sh "$APP_DIR/data/signing.pem"
  echo "서명 키를 만들었습니다 (P-256, $APP_DIR/data/signing.pem, 600)"
}

# One read-only query as the service user. python3 comes with the VM; the sqlite3 command may not be installed there (MC-529).
remote_sql() { # $1: database, $2: query
  sudo -u "$APP_USER" python3 -I -c '
import sqlite3, sys
from urllib.parse import quote
db = sqlite3.connect("file:" + quote(sys.argv[1]) + "?mode=ro", uri=True)
for row in db.execute(sys.argv[2]): print(*row, sep="|")' "$1" "$2"
}

# MC-510 added client and ticket to linking. A Node build from before it inserts nine unnamed values,
# so on the wider table its /healthz is fine while every host/begin fails (MC-520).
remote_can_link() { # $1: the auth folder of a release
  local added
  if [ ! -f "$1/src/main.ts" ] || grep -rqsE 'INSERT INTO linking\([^)]*client[^)]*ticket' "$1/src"; then return 0; fi
  # The table is still the old one if only such builds have run. When it cannot be read, assume it is not.
  added="$(remote_sql "$APP_DIR/data/account.sqlite" \
    "SELECT count(*) FROM pragma_table_info('linking') WHERE name IN ('client','ticket')" 2>/dev/null)" || return 1
  [ "$added" = 0 ]
}

remote_validate() {
  local suffix="$1" dir="$APP_DIR/auth$1" f version pair_version=""
  [ -f "web/dist$suffix/index.html" ] && [[ "$(cat "release$suffix")" =~ ^[a-z0-9][a-z0-9._-]{0,62}$ ]] ||
    { echo "! 빌드 또는 화면 파일이 없습니다 ($suffix)" >&2; return 1; }
  # Two Node builds of the earlier deploy script share the installed units: remote_share_units copies them.
  if [ "$suffix" != .prev ] || [ -d "$dir/units" ] || [ ! -f "$dir/src/main.ts" ] || [ ! -f auth/src/main.ts ]; then
    for f in "$SERVICE.service" mighty-code-backup.service mighty-code-backup.timer nginx-headers.conf; do
      [ -s "$dir/units/$f" ] || { echo "! $dir/units/$f 가 없습니다" >&2; return 1; }
    done
  fi
  if [ "$suffix" = .prev ] && [ -f "$dir/src/main.ts" ]; then
    [ -x "$APP_DIR/node/bin/node" ] && [ -d "$dir/node_modules" ] ||
      { echo "! 이전 빌드의 Node 실행 파일이나 패키지가 없습니다" >&2; return 1; }
    if ! remote_can_link "$dir"; then
      echo "! 되돌리지 않았습니다. 지금 서비스는 그대로 돌고 있습니다." >&2
      echo "  직전 빌드($(cat "release$suffix"))는 MC-510 이전 Node 서버라, 열이 늘어난 linking 표에 새 컴퓨터 연결을 쓰지 못합니다." >&2
      echo "  문제를 고친 커밋이나 정상이던 Rust 커밋을 체크아웃해 scripts/deploy-web.sh 로 다시 올리세요." >&2
      return 1
    fi
  else
    for f in mighty-code-auth mighty-code-backup; do
      # Reject incompatible CPU or shared libraries before touching the running release.
      if ! version="$(sudo -u "$APP_USER" "$dir/$f" --version)" || [[ "$version" != "$f "* ]]; then
        echo "! $dir/$f 실행 실패" >&2; return 1
      fi
      version="${version#* }"
      if [ -z "$version" ] || { [ -n "$pair_version" ] && [ "$version" != "$pair_version" ]; }; then
        echo "! 계정 서버와 백업 도구의 버전이 다릅니다" >&2; return 1
      fi
      pair_version="$version"
    done
  fi
}

# After remote_capture_units: give a previous Node build the units it ran with, under its own build number.
remote_share_units() {
  local dir="auth$1"
  if [ -d "$dir/units" ]; then return; fi
  rm -rf "$dir/units.next"
  cp -R auth/units "$dir/units.next"
  sed -E "s/X-Mighty-Build \"[^\"]*\"/X-Mighty-Build \"$(cat "release$1")\"/" auth/units/nginx-headers.conf \
    > "$dir/units.next/nginx-headers.conf"
  mv "$dir/units.next" "$dir/units"
}

remote_activate() {
  local f
  for f in "$SERVICE.service" mighty-code-backup.service mighty-code-backup.timer; do
    sudo install -m 644 "auth/units/$f" "/etc/systemd/system/$f" || return 1
  done
  sudo systemctl daemon-reload || return 1
  sudo systemctl enable -q "$SERVICE" mighty-code-backup.timer || return 1
  sudo systemctl restart "$SERVICE" || return 1
  remote_wait || return 1
  sudo systemctl restart mighty-code-backup.timer || return 1
  sudo install -m 644 auth/units/nginx-headers.conf "/etc/nginx/snippets/$APP.conf" || return 1
  sudo nginx -t -q && sudo systemctl reload nginx
}

remote_swap() {
  local path
  for path in auth web/dist release; do
    if [ -e "$path" ]; then mv "$path" "$path.swap"; fi
    mv "$path$1" "$path"
    if [ -e "$path.swap" ]; then mv "$path.swap" "$path.prev"; fi
  done
}

remote_switch() {
  local suffix="$1" previous="" state
  cd "$APP_DIR" || return 1
  # Said outright, so that a refusal never depends on the caller's set -e.
  state="$(remote_data_state)" || return 1
  remote_validate "$suffix" || return 1
  if [ "$state" = new ]; then
    # No server has run here. Drop the files of a first install that did not start.
    rm -rf auth web/dist release
  else
    rm -f .first-install
  fi
  if [ -e auth.swap ] || [ -e web/dist.swap ] || [ -e release.swap ]; then
    echo "! 중단된 교체 작업을 먼저 점검하세요" >&2; return 1
  fi
  if [ -e auth ] || [ -e web/dist ] || [ -e release ]; then
    [ -d auth ] && [ -f web/dist/index.html ] && [ -s release ] ||
      { echo "! 현재 빌드가 불완전합니다" >&2; return 1; }
    remote_capture_units
    remote_share_units "$suffix"
    previous=1
  fi
  if [ "$state" = new ]; then
    # Until the first start succeeds, a missing database is not a lost one.
    touch .first-install
    if ! sudo -u "$APP_USER" test -s "$APP_DIR/data/signing.pem"; then
      sudo -u "$APP_USER" rm -f "$APP_DIR/data/signing.pem"
      remote_create_key
    fi
  elif [ "$suffix" = .next ]; then
    remote_backup "$APP_DIR/auth.next/mighty-code-backup"
  else
    remote_backup
  fi
  if [ "$suffix" = .next ]; then rm -rf auth.prev web/dist.prev release.prev; fi
  remote_swap "$suffix"
  if ! remote_activate; then
    if [ -n "$previous" ]; then
      echo "! 새 빌드 시작 실패, 직전 빌드로 돌아갑니다" >&2
      remote_swap .prev
      sudo systemctl reset-failed "$SERVICE" || true
      remote_activate
      if ! remote_can_link auth; then
        echo "! 돌아온 Node 빌드는 새 컴퓨터 연결을 받지 못합니다 (MC-510 이전). 문제를 고쳐 다시 업데이트하세요." >&2
      fi
    elif sudo test -s "$APP_DIR/data/account.sqlite"; then
      rm -f .first-install
    fi
    return 1
  fi
  rm -f .first-install
  echo "release $(cat release)"
}

remote_update() {
  cd "$APP_DIR" || return 1
  rm -rf auth.next web/dist.next release.next
  remote_build_auth
  mkdir -p web
  cp -a stage/web web/dist.next
  echo "$RELEASE" > release.next
  chmod 644 release.next
  remote_switch .next
}

# Prove that the newest backup can be restored. Reads only backups/: the live data and the service are not involved,
# and nothing but counts is printed.
remote_drill() (
  tool="$APP_DIR/auth/mighty-code-backup"
  [ -x "$tool" ] || { echo "! 설치된 mighty-code-backup 이 없습니다 (Node 빌드로 돌아가 있으면 먼저 업데이트하세요)" >&2; exit 1; }
  newest="$(sudo ls -1t "$APP_DIR/backups" | sed -n '/\.sqlite$/p' | sed -n 1p)"
  [ -n "$newest" ] || { echo "! 백업이 없습니다" >&2; exit 1; }
  # The copy holds every account: a folder only the service user can open, removed however this ends.
  dir="$(sudo -u "$APP_USER" mktemp -d /tmp/mighty-drill.XXXXXXXX)"
  trap 'sudo -u "$APP_USER" rm -rf -- "$dir"' EXIT
  trap 'exit 1' HUP INT TERM PIPE
  sudo -u "$APP_USER" "$tool" restore "$APP_DIR/backups/$newest" "$dir/restored.sqlite" ||
    { echo "! $newest 를 복원하지 못했습니다" >&2; exit 1; }
  # Checked again by another program than the one that wrote it. Its errors could quote the data.
  result="$(remote_sql "$dir/restored.sqlite" "
    SELECT (SELECT group_concat(integrity_check) FROM pragma_integrity_check)
      || ' ' || (SELECT count(*) FROM pragma_foreign_key_check)
      || ' ' || (SELECT count(*) FROM accounts)
      || ' ' || (SELECT count(*) FROM hosts)
      || ' ' || ((SELECT count(*) FROM sessions WHERE revoked IS NULL)
        + (SELECT count(*) FROM devices WHERE revoked IS NULL) + (SELECT count(*) FROM linking))" 2>/dev/null)" ||
    { echo "! 복원한 DB 를 읽지 못했습니다" >&2; exit 1; }
  [[ "$result" =~ ^ok\ 0\ ([0-9]+)\ ([0-9]+)\ ([0-9]+)$ ]] || { echo "! 복원한 DB 의 무결성 검사 실패" >&2; exit 1; }
  accounts="${BASH_REMATCH[1]}" computers="${BASH_REMATCH[2]}" live="${BASH_REMATCH[3]}"
  [ "$live" = 0 ] || { echo "! 복원한 DB 에 살아 있는 세션·브라우저·연결 코드가 $live 개 남았습니다" >&2; exit 1; }
  echo "복원 예행 통과: $newest"
  echo "무결성 정상, 계정 $accounts, 컴퓨터 $computers, 살아 있는 세션 0"
)
