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
    cd "$tmp"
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
    remote_packages build-essential pkg-config libssl-dev ca-certificates xz-utils
    install -d -m 700 "$APP_DIR/build"
    remote_rust "$rust"
    (
      cd "$bins"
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

remote_validate() {
  local suffix="$1" dir="$APP_DIR/auth$1" f version
  [ -f "web/dist$suffix/index.html" ] && [[ "$(cat "release$suffix")" =~ ^[a-z0-9][a-z0-9._-]{0,62}$ ]] ||
    { echo "! 빌드 또는 화면 파일이 없습니다 ($suffix)" >&2; return 1; }
  sudo -u "$APP_USER" test -s "$APP_DIR/data/signing.pem" && sudo -u "$APP_USER" test -r "$APP_DIR/data/signing.pem" ||
    { echo "! 기존 서명 키를 먼저 확인하세요" >&2; return 1; }
  for f in "$SERVICE.service" mighty-code-backup.service mighty-code-backup.timer nginx-headers.conf; do
    [ -s "$dir/units/$f" ] || { echo "! $dir/units/$f 가 없습니다" >&2; return 1; }
  done
  if [ "$suffix" = .prev ] && [ -f "$dir/src/main.ts" ]; then
    [ -x "$APP_DIR/node/bin/node" ] && [ -d "$dir/node_modules" ] ||
      { echo "! 이전 빌드의 Node 실행 파일이나 패키지가 없습니다" >&2; return 1; }
  else
    for f in mighty-code-auth mighty-code-backup; do
      # Reject incompatible CPU, glibc or OpenSSL before touching the running release.
      if ! version="$(sudo -u "$APP_USER" "$dir/$f" --version)" || [[ "$version" != "$f "* ]]; then
        echo "! $dir/$f 실행 실패" >&2; return 1
      fi
    done
  fi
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
  local suffix="$1" previous=""
  cd "$APP_DIR"
  remote_validate "$suffix"
  if [ -e auth.swap ] || [ -e web/dist.swap ] || [ -e release.swap ]; then
    echo "! 중단된 교체 작업을 먼저 점검하세요" >&2; return 1
  fi
  if [ -e auth ] || [ -e web/dist ] || [ -e release ]; then
    [ -d auth ] && [ -f web/dist/index.html ] && [ -s release ] ||
      { echo "! 현재 빌드가 불완전합니다" >&2; return 1; }
    if sudo systemctl is-active -q "$SERVICE" && ! sudo test -s "$APP_DIR/data/account.sqlite"; then
      echo "! 실행 중인 서버의 DB가 없습니다. 이전 데이터를 확인하세요" >&2; return 1
    fi
    remote_capture_units
    previous=1
  fi
  if [ "$suffix" = .next ]; then
    remote_backup "$APP_DIR/auth.next/mighty-code-backup"
    rm -rf auth.prev web/dist.prev release.prev
  else
    remote_backup
  fi
  remote_swap "$suffix"
  if ! remote_activate; then
    if [ -n "$previous" ]; then
      echo "! 새 빌드 시작 실패, 직전 빌드로 돌아갑니다" >&2
      remote_swap .prev
      sudo systemctl reset-failed "$SERVICE"
      remote_activate
    fi
    return 1
  fi
  echo "release $(cat release)"
}

remote_update() {
  cd "$APP_DIR"
  rm -rf auth.next web/dist.next release.next
  remote_build_auth
  mkdir -p web
  cp -a stage/web web/dist.next
  echo "$RELEASE" > release.next
  chmod 644 release.next
  remote_switch .next
}
