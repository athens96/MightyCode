#!/usr/bin/env bash
# MC-475: renders mockups.html into PNGs with Chrome for Testing (never regular Chrome; see .claude/rules/checks.md).
#   docs/design/widget-redesign/render.sh                 # generic home screen -> docs/design/widget-redesign/*.png
#   docs/design/widget-redesign/render.sh ~/home.jpg out  # your own home screen screenshot (keep it out of git)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
bg="${1:-}"
out="${2:-$here}"
chrome="${MIGHTY_CHROME_FOR_TESTING:?set MIGHTY_CHROME_FOR_TESTING to Chrome for Testing}"
mkdir -p "$out"
query=""
[ -n "$bg" ] && query="&bg=file://$(cd "$(dirname "$bg")" && pwd)/$(basename "$bg")"

shot() { # name design width height
  local profile
  profile="$(mktemp -d)"
  "$chrome" --headless=new --disable-gpu --hide-scrollbars --no-first-run --user-data-dir="$profile" \
    --allow-file-access-from-files --force-device-scale-factor=2 --window-size="$3,$4" \
    --virtual-time-budget=2000 --screenshot="$out/$1.png" "file://$here/mockups.html?d=$2$query" >/dev/null 2>&1
  rm -rf "$profile"
  echo "$out/$1.png"
}

shot 00-overview all 1700 1520
for d in now A B C D E F; do
  name="$(echo "$d" | tr 'A-Z' 'a-z')"
  case "$d" in now) file="01-current" ;; *) file="10-$name" ;; esac
  shot "$file" "$d" 1250 1200
done
