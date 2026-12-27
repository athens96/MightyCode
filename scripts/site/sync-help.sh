#!/usr/bin/env bash
# Usage: scripts/site/sync-help.sh
#
# Optional local copy for offline use after `node scripts/help/build.mjs --shots <dir>`.
# The public website redirects document links to the app's help on R2.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
SRC="$ROOT/docs/help/site"
DEST="$ROOT/site/help"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/mighty-help-sync.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
cp -RP "$SRC" "$WORK/site"
node "$ROOT/scripts/help/build.mjs" --check-site --out "$WORK/site" >/dev/null
if [ -L "$ROOT/site" ] || [ -L "$DEST" ]; then
  echo "sync-help: refusing to replace files through a symlink: $DEST" >&2
  exit 1
fi
mkdir -p "$DEST"
rsync -ac --delete --exclude='.*' "$WORK/site/" "$DEST/"
echo "sync-help: copied $(find "$DEST" -type f | wc -l | tr -d ' ') files to site/help"
