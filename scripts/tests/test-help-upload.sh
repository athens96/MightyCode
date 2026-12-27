#!/bin/bash
# Proves scripts/help/upload.sh sends only what changed, several at a time, without the
# network: a fake curl answers the HEAD checks from a fixture table (some objects unchanged,
# some changed, missing, with a multipart ETag, with the wrong cache-control, one check
# failing), and a fake wrangler records every put and can fail a key once or for good.
#
# Checks: only the changed, missing and unchecked objects are put, with the right content
# type and cache-control; the two keys of an index.html are checked one by one; --all puts
# everything without asking; --dry-run puts nothing; a failed put is tried again; a put that
# keeps failing makes the run fail after the rest of its step, and the later steps (pages,
# root) are not sent; puts run in parallel, and --jobs 1 runs them one at a time.
set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
UPLOAD="$PROJECT_ROOT/scripts/help/upload.sh"
BASH_BIN="${BASH:-bash}"
# Sorted key lists below are compared byte by byte.
export LC_ALL=C

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

WORK="$(mktemp -d "${TMPDIR:-/tmp}/mighty-help-upload-test.XXXXXX")"
cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

md5_of() {
  if command -v md5sum >/dev/null 2>&1; then md5sum < "$1" | cut -d' ' -f1; else md5 -q "$1"; fi
}

# The fixture site. .wrangler/ is wrangler's own cache and must never be uploaded.
SITE="$WORK/site"
mkdir -p "$SITE/en/img" "$SITE/ko/img" "$SITE/.wrangler/cache"
printf '<meta http-equiv="refresh" content="0; url=ko/">\n' > "$SITE/index.html"
printf '<html>en</html>\n' > "$SITE/en/index.html"
printf '<html>ko</html>\n' > "$SITE/ko/index.html"
for name in a b c; do printf 'picture %s\n' "$name" > "$SITE/en/img/$name.webp"; done
for name in d e; do printf 'picture %s\n' "$name" > "$SITE/ko/img/$name.webp"; done
printf '{"pages":[]}\n' > "$SITE/search.json"
printf '{}\n' > "$SITE/.wrangler/cache/wrangler-account.json"
printf '{}\n' > "$SITE/.help-build.json"

HTML="text/html; charset=utf-8"
WEBP="image/webp"
PIC_CACHE="public, max-age=3600"
# path<TAB>status<TAB>etag<TAB>content-type<TAB>cache-control, or path<TAB>fail.
# A path missing from the table answers 404.
HEADS="$WORK/heads.tsv"
{
  printf 'help/en/img/a.webp\t200\t"%s"\t%s\t%s\n' "$(md5_of "$SITE/en/img/a.webp")" "$WEBP" "$PIC_CACHE"
  printf 'help/en/img/b.webp\t200\t"%s"\t%s\t%s\n' "0123456789abcdef0123456789abcdef" "$WEBP" "$PIC_CACHE"
  printf 'help/ko/img/d.webp\tfail\n'
  printf 'help/ko/img/e.webp\t200\t"%s"\t%s\t%s\n' "$(md5_of "$SITE/ko/img/e.webp")" "$WEBP" "no-cache"
  printf 'help/search.json\t200\t"%s"\t%s\t%s\n' "0123456789abcdef0123456789abcdef-2" "application/json" "$PIC_CACHE"
  printf 'help/en/index.html\t200\t"%s"\t%s\t%s\n' "$(md5_of "$SITE/en/index.html")" "$HTML" "no-cache"
  printf 'help/en/\t200\t"%s"\t%s\t%s\n' "ffffffffffffffffffffffffffffffff" "$HTML" "no-cache"
  printf 'help/ko/index.html\t200\t"%s"\t%s\t%s\n' "$(md5_of "$SITE/ko/index.html")" "$HTML" "no-cache"
  printf 'help/ko/\t200\t"%s"\t%s\t%s\n' "$(md5_of "$SITE/ko/index.html")" "$HTML" "no-cache"
  printf 'help/index.html\t200\t"%s"\t%s\t%s\n' "$(md5_of "$SITE/index.html")" "$HTML" "no-cache"
} > "$HEADS"

P="mightycode/help"
# What a normal run must send: changed, missing, unchecked (failed HEAD), multipart ETag,
# wrong cache-control, and the stale folder key of en/index.html and the missing root key.
EXPECTED_SENT="$P/
$P/en/
$P/en/img/b.webp
$P/en/img/c.webp
$P/ko/img/d.webp
$P/ko/img/e.webp
$P/search.json"
ALL_KEYS="$P/
$P/en/
$P/en/img/a.webp
$P/en/img/b.webp
$P/en/img/c.webp
$P/en/index.html
$P/index.html
$P/ko/
$P/ko/img/d.webp
$P/ko/img/e.webp
$P/ko/index.html
$P/search.json"

BIN="$WORK/bin"
mkdir -p "$BIN"
# Verify a private copy, then simulate a concurrent preview changing the original.
cat > "$BIN/node" <<'EOF'
#!/bin/bash
set -eu
[ "$1 $2 $3" = "$FAKE_ROOT/scripts/help/build.mjs --check-site --out" ]
[ "$4" != "$FAKE_SITE" ]
[ ! -e "$4/.wrangler" ]
cmp "$4/.help-build.json" "$FAKE_SITE/.help-build.json"
cmp "$4/en/img/a.webp" "$FAKE_SITE/en/img/a.webp"
if [ "${FAKE_REBUILD:-0}" = 1 ]; then printf 'changed' > "$FAKE_SITE/en/img/a.webp"; fi
exit "${FAKE_CHECK_STATUS:-0}"
EOF
cat > "$BIN/curl" <<'EOF'
#!/bin/bash
# Fake curl -sSI <url>: answers from $FAKE_HEADS by the path after /mightycode/.
for url in "$@"; do :; done
echo "$url" >> "$FAKE_RUN/curl.log"
path="${url#*/mightycode/}"
line="$(awk -F'\t' -v p="$path" '$1 == p { print; exit }' "$FAKE_HEADS")"
if [ -z "$line" ]; then
  printf 'HTTP/1.1 404 Not Found\r\nContent-Type: text/plain;charset=UTF-8\r\n\r\n'
  exit 0
fi
status="$(printf '%s' "$line" | cut -f2)"
if [ "$status" = "fail" ]; then
  echo "curl: (28) Operation timed out" >&2
  exit 28
fi
printf 'HTTP/1.1 %s OK\r\nETag: %s\r\nContent-Type: %s\r\nCache-Control: %s\r\n\r\n' \
  "$status" "$(printf '%s' "$line" | cut -f3)" "$(printf '%s' "$line" | cut -f4)" "$(printf '%s' "$line" | cut -f5)"
EOF
cat > "$BIN/wrangler" <<'EOF'
#!/bin/bash
# Fake wrangler: logs "key|content-type|cache-control" for each put that succeeds.
# FAKE_FLAKY_KEY fails its first put, FAKE_FAIL_KEY fails every put. It also records how
# many puts were running at once, to prove the parallelism.
if [ "$1" = "whoami" ]; then echo whoami >> "$FAKE_RUN/wrangler.log"; exit 0; fi
[ "$1 $2 $3" = "r2 object put" ] || { echo "fake wrangler: unexpected $*" >&2; exit 2; }
target="$4"; shift 4
file="" type="" cache="" remote=0
while [ $# -gt 0 ]; do
  case "$1" in
    --file) file="$2"; shift ;;
    --content-type) type="$2"; shift ;;
    --cache-control) cache="$2"; shift ;;
    --remote) remote=1 ;;
  esac
  shift
done
key="${target#mightycode/}"
[ "$remote" -eq 1 ] || { echo "fake wrangler: put without --remote" >&2; exit 2; }
[ -f "$file" ] || { echo "fake wrangler: no file $file" >&2; exit 2; }
if [ "$file" = "./en/img/a.webp" ] && [ "$(cat "$file")" != "picture a" ]; then
  echo "fake wrangler: sent a changed picture" >&2
  exit 2
fi
touch "$FAKE_RUN/active.$$"
active="$(ls "$FAKE_RUN" | grep -c '^active\.')"
echo "$active" >> "$FAKE_RUN/concurrency.log"
sleep "${FAKE_PUT_SECONDS:-0}"
rm -f "$FAKE_RUN/active.$$"
if [ "$key" = "${FAKE_FAIL_KEY:-}" ]; then
  echo "$key" >> "$FAKE_RUN/attempts.log"
  echo "✘ [ERROR] internal error, try again" >&2
  exit 1
fi
if [ "$key" = "${FAKE_FLAKY_KEY:-}" ] && [ ! -f "$FAKE_RUN/flaky-done" ]; then
  touch "$FAKE_RUN/flaky-done"
  echo "$key" >> "$FAKE_RUN/attempts.log"
  echo "✘ [ERROR] internal error, try again" >&2
  exit 1
fi
echo "$key" >> "$FAKE_RUN/attempts.log"
echo "$key|$type|$cache" >> "$FAKE_RUN/wrangler.log"
echo "Upload complete."
EOF
chmod +x "$BIN/curl" "$BIN/wrangler" "$BIN/node"

# Only the fakes and the system tools: a real wrangler or curl must never be reached.
SYS_PATH="/usr/bin:/bin:/usr/sbin:/sbin"
export FAKE_HEADS="$HEADS" FAKE_ROOT="$PROJECT_ROOT" FAKE_SITE="$SITE" HELP_UPLOAD_RETRY_DELAY=0

# run <name> <args>...: runs the upload in a fresh run folder; sets RUN, OUT, ERR, STATUS.
run() {
  local name="$1"
  shift
  RUN="$WORK/run-$name"
  mkdir -p "$RUN"
  : > "$RUN/wrangler.log"; : > "$RUN/curl.log"; : > "$RUN/attempts.log"; : > "$RUN/concurrency.log"
  STATUS=0
  FAKE_RUN="$RUN" PATH="$BIN:$SYS_PATH" "$BASH_BIN" "$UPLOAD" "$@" "$SITE" >"$RUN/out" 2>"$RUN/err" || STATUS=$?
  OUT="$(cat "$RUN/out")"
  ERR="$(cat "$RUN/err")"
}
put_keys() { grep -v '^whoami$' "$RUN/wrangler.log" | cut -d'|' -f1 | sort; }
show() { printf '%s\n--- stdout\n%s\n--- stderr\n%s\n' "$1" "$OUT" "$ERR"; }

# A stale site stops before any public checks or uploads, even with the old test override.
for mode in --dry-run --all; do
  HELP_UPLOAD_SKIP_CHECK=1 FAKE_CHECK_STATUS=1 run stale "$mode"
  [ "$STATUS" -ne 0 ] || fail "$mode accepted a stale site"
  [ ! -s "$RUN/curl.log" ] && [ ! -s "$RUN/wrangler.log" ] || fail "$mode reached the network for a stale site"
done

# 1. --dry-run checks every key, lists what it would send, and sends nothing.
FAKE_REBUILD=1 run dry --dry-run
[ "$(cat "$SITE/en/img/a.webp")" = changed ] || fail "the dry run did not verify a snapshot"
printf 'picture a\n' > "$SITE/en/img/a.webp"
[ "$STATUS" -eq 0 ] || fail "$(show "the dry run failed")"
[ ! -s "$RUN/wrangler.log" ] || fail "the dry run called wrangler: $(cat "$RUN/wrangler.log")"
listed="$(printf '%s\n' "$OUT" | sed -n 's#^would put mightycode/\([^ ]*\) .*#\1#p' | sort)"
[ "$listed" = "$EXPECTED_SENT" ] || fail "$(show "the dry run listed the wrong objects: $listed")"
[ "$(printf '%s\n' "$OUT" | tail -n 1)" = "help upload: dry run, 7 to send, 5 unchanged, nothing sent" ] ||
  fail "$(show "the dry run's last line is wrong")"
[ "$(wc -l < "$RUN/curl.log" | tr -d ' ')" -eq 12 ] || fail "the dry run did not check each of the 12 keys once"
grep -qx 'https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/help/en/' "$RUN/curl.log" ||
  fail "the folder key of en/index.html was not checked at its public URL"
grep -q 'wrangler-account' "$RUN/curl.log" && fail "the .wrangler cache was checked"
printf '%s\n' "$OUT" | grep -q 'search.json (application/json) (no MD5 ETag)' ||
  fail "$(show "the dry run did not say why search.json is sent")"

# 2. A real run puts exactly the changed objects, retries a failed put, and runs in order.
FAKE_FLAKY_KEY="$P/en/img/b.webp" FAKE_PUT_SECONDS=0.3 run real
[ "$STATUS" -eq 0 ] || fail "$(show "the upload failed")"
[ "$(put_keys)" = "$EXPECTED_SENT" ] || fail "$(show "the upload put the wrong objects: $(put_keys)")"
[ "$(grep -c "^$P/en/img/b.webp$" "$RUN/attempts.log")" -eq 2 ] || fail "the flaky put was not tried exactly twice"
printf '%s\n' "$ERR" | grep -q "help upload: retrying $P/en/img/b.webp" || fail "$(show "the retry was not reported")"
[ "$(printf '%s\n' "$OUT" | tail -n 1)" = "help upload: 7 objects sent, 5 unchanged" ] ||
  fail "$(show "the upload's last line is wrong")"
grep -qx "$P/en/img/b.webp|image/webp|public, max-age=3600" "$RUN/wrangler.log" || fail "a picture got the wrong headers"
grep -qx "$P/search.json|application/json|public, max-age=3600" "$RUN/wrangler.log" || fail "search.json got the wrong headers"
grep -qx "$P/en/|text/html; charset=utf-8|no-cache" "$RUN/wrangler.log" || fail "a page got the wrong headers"
grep -qx "$P/|text/html; charset=utf-8|no-cache" "$RUN/wrangler.log" || fail "the root got the wrong headers"
grep -qx whoami "$RUN/wrangler.log" || fail "the sign-in was not refreshed before the parallel puts"
# Pictures, then pages, then the root.
order="$(grep -v '^whoami$' "$RUN/wrangler.log" | cut -d'|' -f1 | awk -v p="$P/" '
  $0 == p { print 3; next } /\/$/ { print 2; next } { print 1 }' | tr -d '\n')"
[ "$order" = "1111123" ] || fail "the upload order was not pictures, pages, root: $order"
# Every output line is whole: no line of one worker is broken by another's.
bad="$(printf '%s\n' "$OUT" | grep -Ev '^(put mightycode/[^ ]+ \([^)]+\)|help upload: .*)$' || true)"
[ -z "$bad" ] || fail "$(show "mixed or unexpected output lines: $bad")"
[ "$(sort -n "$RUN/concurrency.log" | tail -n 1)" -ge 2 ] || fail "the puts did not run in parallel"

# 3. --jobs 1 runs one put at a time.
FAKE_PUT_SECONDS=0.1 run serial --jobs 1
[ "$STATUS" -eq 0 ] || fail "$(show "the --jobs 1 upload failed")"
[ "$(sort -n "$RUN/concurrency.log" | tail -n 1)" -eq 1 ] || fail "--jobs 1 ran puts at the same time"

# 4. --all puts every key without checking.
FAKE_REBUILD=1 run all --all
printf 'picture a\n' > "$SITE/en/img/a.webp"
[ "$STATUS" -eq 0 ] || fail "$(show "the --all upload failed")"
[ "$(put_keys)" = "$ALL_KEYS" ] || fail "$(show "--all did not put every object: $(put_keys)")"
[ ! -s "$RUN/curl.log" ] || fail "--all still checked the bucket"
[ "$(printf '%s\n' "$OUT" | tail -n 1)" = "help upload: 12 objects sent, 0 unchanged" ] ||
  fail "$(show "the --all upload's last line is wrong")"

# 5. A put that keeps failing: the rest of the pictures still go, pages and root do not,
#    and the run fails naming the key.
FAKE_FAIL_KEY="$P/en/img/c.webp" run broken
[ "$STATUS" -ne 0 ] || fail "$(show "a permanent failure did not fail the run")"
[ "$(grep -c "^$P/en/img/c.webp$" "$RUN/attempts.log")" -eq 3 ] || fail "the failing put was not tried three times"
expected_pictures="$(printf '%s\n' "$EXPECTED_SENT" | grep -v '/$' | grep -v "en/img/c.webp")"
[ "$(put_keys)" = "$expected_pictures" ] || fail "$(show "after a failure the wrong objects were put: $(put_keys)")"
printf '%s\n' "$ERR" | grep -q "$P/en/img/c.webp failed three times" || fail "$(show "the failure was not reported")"
printf '%s\n' "$ERR" | grep -qx "  $P/en/img/c.webp" || fail "$(show "the failed key was not listed")"
printf '%s\n' "$ERR" | grep -q "internal error, try again" || fail "$(show "wrangler's error was not shown")"

# 6. Without wrangler a real run refuses; a dry run does not need it.
NOWR="$WORK/bin-no-wrangler"
mkdir -p "$NOWR"
cp "$BIN/curl" "$NOWR/curl"
cp "$BIN/node" "$NOWR/node"
if PATH="$NOWR:$SYS_PATH" command -v wrangler >/dev/null 2>&1; then
  echo "skip: a wrangler is installed in $SYS_PATH, so its absence cannot be tested"
else
  STATUS=0
  out="$(FAKE_RUN="$WORK/run-dry" PATH="$NOWR:$SYS_PATH" "$BASH_BIN" "$UPLOAD" "$SITE" 2>&1)" || STATUS=$?
  [ "$STATUS" -ne 0 ] && printf '%s\n' "$out" | grep -q "wrangler is not installed" ||
    fail "a run without wrangler did not refuse: $out"
  FAKE_RUN="$WORK/run-dry" PATH="$NOWR:$SYS_PATH" "$BASH_BIN" "$UPLOAD" --dry-run "$SITE" >/dev/null 2>&1 ||
    fail "a dry run without wrangler failed"
fi

# 7. A bad --jobs is refused before anything happens.
run badjobs --jobs 0
[ "$STATUS" -ne 0 ] || fail "--jobs 0 was accepted"
[ ! -s "$RUN/curl.log" ] && [ ! -s "$RUN/wrangler.log" ] || fail "--jobs 0 still checked or put"

echo "PASS: help upload sends only changed objects, in parallel, with retries ($("$BASH_BIN" -c 'echo $BASH_VERSION'))"
