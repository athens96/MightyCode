#!/usr/bin/env bash
# Usage: scripts/help/upload.sh [--dry-run] [--all] [--jobs N] [site-dir]
#
# Uploads the built help site (node scripts/help/build.mjs --shots <dir>) to the R2 bucket
# `mightycode` under `mightycode/help/`, the way releases are uploaded:
# `wrangler r2 object put <bucket>/<key> --file … --remote` (wrangler 4 writes to a local
# simulator without --remote). wrangler signs in through its own OAuth login; this script
# reads no keys and prints only the object keys it writes.
#
# Only objects that changed are sent: each key's public URL is asked for its ETag (the MD5 of
# a single-part upload), content type and cache-control, and the object is sent when any of
# them differs from the local file, when it is missing, or when the check fails. --all sends
# everything without asking. --dry-run does the checks and lists what it would send.
# Checks and uploads run N at a time (--jobs N or HELP_UPLOAD_JOBS, default 8).
#
# Order: pictures first, then the language pages, then the root redirect, so a page is never
# live before its pictures. Each `<dir>/index.html` is also written at the key `<dir>/`,
# because the public bucket URL does not add index.html (the apps open …/help/<lang>/).
# Pages are no-cache so a fix shows at once; pictures are cached for an hour.
set -euo pipefail

BUCKET="mightycode"
PREFIX="mightycode/help"
# The bucket's public address serves the keys under `mightycode/` (scripts/release.py PUBLIC_BASE).
PUBLIC_BASE="https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode"
DRY_RUN=0
ALL=0
JOBS="${HELP_UPLOAD_JOBS:-8}"
SITE=""
while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) DRY_RUN=1 ;;
    --all) ALL=1 ;;
    --jobs) [ $# -ge 2 ] || { echo "help upload: --jobs needs a number" >&2; exit 2; }; JOBS="$2"; shift ;;
    --jobs=*) JOBS="${1#--jobs=}" ;;
    -h|--help) sed -n '2,19p' "$0"; exit 0 ;;
    *) SITE="$1" ;;
  esac
  shift
done
case "$JOBS" in
  ''|*[!0-9]*|0) echo "help upload: --jobs must be a positive number, not '$JOBS'" >&2; exit 2 ;;
esac
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
SITE="${SITE:-$ROOT/docs/help/site}"
# The wait between tries is attempt × this many seconds; the test sets 0 so it does not sleep.
RETRY_DELAY="${HELP_UPLOAD_RETRY_DELAY:-5}"

if [ -L "$SITE" ] || [ ! -f "$SITE/index.html" ] || [ ! -f "$SITE/.help-build.json" ]; then
  echo "help upload: need a verified build at $SITE; run node scripts/help/build.mjs --shots <dir> first" >&2
  exit 1
fi
WORK="$(mktemp -d "${TMPDIR:-/tmp}/mighty-help-upload.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
# Keep the bytes we verified, even if a preview rebuilds SITE during the HEAD checks.
# Start with no Wrangler cache in the directory from which we run Wrangler.
mkdir "$WORK/site"
cp -RP "$SITE/.help-build.json" "$SITE"/* "$WORK/site/"
node "$ROOT/scripts/help/build.mjs" --check-site --out "$WORK/site" >/dev/null
if [ "$DRY_RUN" -eq 0 ] && ! command -v wrangler >/dev/null 2>&1; then
  echo "help upload: wrangler is not installed" >&2
  exit 1
fi
if [ "$ALL" -eq 0 ] && ! command -v curl >/dev/null 2>&1; then
  echo "help upload: curl is not installed (needed to find the changed files; --all skips that)" >&2
  exit 1
fi
if command -v md5sum >/dev/null 2>&1; then
  MD5_TOOL="md5sum"
elif command -v md5 >/dev/null 2>&1; then
  MD5_TOOL="md5"
else
  MD5_TOOL=""
  if [ "$ALL" -eq 0 ]; then
    echo "help upload: neither md5sum nor md5 is installed (needed to find the changed files; --all skips that)" >&2
    exit 1
  fi
fi

mkdir -p "$WORK/state" "$WORK/log"

content_type() {
  case "$1" in
    *.html) echo "text/html; charset=utf-8" ;;
    *.webp) echo "image/webp" ;;
    *.png)  echo "image/png" ;;
    *.css)  echo "text/css; charset=utf-8" ;;
    *.js)   echo "text/javascript; charset=utf-8" ;;
    *.json) echo "application/json" ;;
    *.svg)  echo "image/svg+xml" ;;
    *) echo "" ;;
  esac
}

cache_control() {
  case "$1" in
    *.html) echo "no-cache" ;;
    *) echo "public, max-age=3600" ;;
  esac
}

local_md5() {
  if [ "$MD5_TOOL" = "md5sum" ]; then
    md5sum < "$1" | cut -d' ' -f1
  else
    md5 -q "$1"
  fi
}

# One header's value from a HEAD response, without the CR and the surrounding spaces.
header_value() { # header_value <headers> <lower-case name>
  printf '%s\n' "$1" | tr -d '\r' | awk -v name="$2" '
    { i = index($0, ":"); if (i == 0) next
      if (tolower(substr($0, 1, i - 1)) != name) next
      v = substr($0, i + 1); sub(/^[ \t]+/, "", v); sub(/[ \t]+$/, "", v); print v; exit }'
}

# Runs in a worker: decides whether one key must be sent and writes "send <reason>" or
# "same" to its state file. A failed or odd answer means "send": sending again is harmless,
# leaving a stale object is not.
check_one() { # check_one <index> <file> <key>
  local i="$1" file="$2" key="$3" headers status etag want verdict
  local url="$PUBLIC_BASE/${key#mightycode/}"
  if ! headers="$(curl -sSI --max-time 30 "$url" 2>/dev/null)"; then
    verdict="send (check failed)"
  else
    status="$(printf '%s\n' "$headers" | tr -d '\r' | awk 'NR == 1 { print $2 }')"
    etag="$(header_value "$headers" etag | sed -e 's#^W/##' -e 's/"//g' | tr 'A-F' 'a-f')"
    if [ "$status" = "404" ]; then
      verdict="send (missing)"
    elif [ "$status" != "200" ]; then
      verdict="send (HTTP ${status:-?})"
    elif ! printf '%s' "$etag" | grep -Eq '^[0-9a-f]{32}$'; then
      # A multipart upload's ETag is not the file's MD5, so it cannot prove anything.
      verdict="send (no MD5 ETag)"
    elif [ "$etag" != "$(local_md5 "$file")" ]; then
      verdict="send (changed)"
    else
      want="$(content_type "$file")"
      if [ "$(header_value "$headers" content-type)" != "$want" ]; then
        verdict="send (content type)"
      elif [ "$(header_value "$headers" cache-control)" != "$(cache_control "$file")" ]; then
        verdict="send (cache-control)"
      else
        verdict="same"
      fi
    fi
  fi
  printf '%s\n' "$verdict" > "$WORK/state/$i"
}

# Runs in a worker: sends one object, three tries. Each message is a single printf so the
# lines of parallel workers never mix inside a line.
put_one() { # put_one <index> <file> <key>
  local i="$1" file="$2" key="$3" type cache attempt log="$WORK/log/$1"
  type="$(content_type "$file")"
  cache="$(cache_control "$file")"
  # R2 answers an occasional 500 "internal error, try again"; three tries, then give up.
  for attempt in 1 2 3; do
    if wrangler r2 object put "$BUCKET/$key" --file "$file" --content-type "$type" --cache-control "$cache" --remote >"$log" 2>&1; then
      printf 'put %s (%s)\n' "$BUCKET/$key" "$type"
      return 0
    fi
    if [ "$attempt" -lt 3 ]; then
      printf 'help upload: retrying %s\n' "$key" >&2
      sleep $((attempt * RETRY_DELAY))
    fi
  done
  printf 'help upload: %s failed three times:\n%s\n' "$key" "$(tail -n 5 "$log" | sed 's/^/  /')" >&2
  printf '%s\n' "$key" >> "$WORK/failed"
  return 1
}

export BUCKET PUBLIC_BASE WORK RETRY_DELAY MD5_TOOL
export -f content_type cache_control local_md5 header_value check_one put_one

cd "$WORK/site"
# The plan, in upload order. PHASE: 1 pictures and other files, 2 language pages, 3 root.
FILES=(); KEYS=(); PHASES=()
add() { FILES+=("$1"); KEYS+=("$2"); PHASES+=("$3"); }
while IFS= read -r -d '' file; do
  add "$file" "$PREFIX/${file#./}" 1
done < <(find . -path '*/.*' -prune -o -type f ! -name '*.html' -print0 | sort -z)
while IFS= read -r -d '' file; do
  rel="${file#./}"
  add "$file" "$PREFIX/$rel" 2
  add "$file" "$PREFIX/$(dirname "$rel")/" 2
done < <(find . -mindepth 2 -path '*/.*' -prune -o -type f -name '*.html' -print0 | sort -z)
add "./index.html" "$PREFIX/index.html" 3
add "./index.html" "$PREFIX/" 3
total=${#FILES[@]}

# Stop before anything is checked or sent when a file has no content type.
for file in "${FILES[@]}"; do
  if [ -z "$(content_type "$file")" ]; then
    echo "help upload: no content type for $file" >&2
    exit 1
  fi
done

# Feeds "<index> <file> <key>" triples, NUL-separated, for the given indices to a worker.
run_parallel() { # run_parallel <function> <index>...
  local fn="$1" i
  shift
  [ $# -gt 0 ] || return 0
  for i in "$@"; do printf '%s\0%s\0%s\0' "$i" "${FILES[$i]}" "${KEYS[$i]}"; done |
    xargs -0 -n 3 -P "$JOBS" "$BASH" -c "$fn \"\$@\"" _
}

all_indices=()
i=0
while [ "$i" -lt "$total" ]; do all_indices+=("$i"); i=$((i + 1)); done

if [ "$ALL" -eq 1 ]; then
  for i in "${all_indices[@]}"; do echo "send (--all)" > "$WORK/state/$i"; done
else
  # check_one never fails; a broken worker leaves no state file and counts as "send" below.
  run_parallel check_one "${all_indices[@]}" || true
fi

send=0; same=0
for i in "${all_indices[@]}"; do
  verdict="$(cat "$WORK/state/$i" 2>/dev/null || echo "send (check failed)")"
  echo "$verdict" > "$WORK/state/$i"
  if [ "$verdict" = "same" ]; then
    same=$((same + 1))
  else
    send=$((send + 1))
    if [ "$DRY_RUN" -eq 1 ]; then
      echo "would put $BUCKET/${KEYS[$i]} ($(content_type "${FILES[$i]}")) ${verdict#send }"
    fi
  fi
done

if [ "$DRY_RUN" -eq 1 ]; then
  echo "help upload: dry run, $send to send, $same unchanged, nothing sent"
  exit 0
fi
echo "help upload: $send to send, $same unchanged"

if [ "$send" -gt 0 ]; then
  # Parallel wranglers would each refresh an expired OAuth token at once; one call first
  # refreshes it for all of them. A failure here shows up again on the first put.
  wrangler whoami >/dev/null 2>&1 || true
fi

for phase in 1 2 3; do
  todo=()
  for i in "${all_indices[@]}"; do
    if [ "${PHASES[$i]}" = "$phase" ] && [ "$(cat "$WORK/state/$i")" != "same" ]; then todo+=("$i"); fi
  done
  # ${todo[@]} of an empty array is an unbound variable error under set -u in bash 3.2.
  [ "${#todo[@]}" -gt 0 ] || continue
  run_parallel put_one "${todo[@]}" || true
  # A later phase must not go live without the earlier one (pages without their pictures).
  if [ -f "$WORK/failed" ]; then break; fi
done

if [ -f "$WORK/failed" ]; then
  failed="$(wc -l < "$WORK/failed" | tr -d ' ')"
  echo "help upload: these objects failed; later steps were not sent:" >&2
  sed 's/^/  /' "$WORK/failed" >&2
  echo "help upload: $failed of $send objects failed, $same unchanged" >&2
  exit 1
fi
echo "help upload: $send objects sent, $same unchanged"
