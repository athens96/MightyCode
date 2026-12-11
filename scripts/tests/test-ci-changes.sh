#!/bin/bash
# Proves scripts/ci-changes.sh's decisions on throwaway git repositories (no network): what a release commit that only
# bumps the version runs (the build and the help screenshots, but not the Rust checks, the app's tests or the smoke the release
# PR already ran: MC-280, MC-320), that a release commit or push touching anything else keeps them, and what pull requests
# and dispatches run.
set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
SCRIPT="$PROJECT_ROOT/scripts/ci-changes.sh"

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

WORK="$(mktemp -d "${TMPDIR:-/tmp}/mighty-ci-changes.XXXXXX")"
cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

# A repository with the files a release commit touches, at version 0.1.0.
new_repo() {
  local repo="$WORK/$1"
  mkdir -p "$repo/native/tauri/src-tauri/src"
  git -C "$repo" init -q
  git -C "$repo" config user.email ci@example.invalid
  git -C "$repo" config user.name ci
  git -C "$repo" config commit.gpgsign false
  echo 0.1.0 > "$repo/VERSION"
  printf '[[package]]\nname = "mightycode"\nversion = "0.1.0"\n\n[[package]]\nname = "serde"\nversion = "1.0.0"\n' \
    > "$repo/native/tauri/Cargo.lock"
  printf '[package]\nname = "mightycode"\nversion = "0.1.0"\n\n[dependencies]\nserde = "1.0.0"\n' \
    > "$repo/native/tauri/src-tauri/Cargo.toml"
  echo 'fn main() {}' > "$repo/native/tauri/src-tauri/src/main.rs"
  echo '# notes' > "$repo/README.md"
  git -C "$repo" add .
  git -C "$repo" commit -qm "base"
  echo "$repo"
}

# The version bump release.py's version step makes: VERSION and the app's own version line in the two Cargo files.
bump_version() {
  local repo="$1" from="${2:-0.1.0}" to="${3:-0.1.1}" file
  echo "$to" > "$repo/VERSION"
  for file in native/tauri/Cargo.lock native/tauri/src-tauri/Cargo.toml; do
    sed -i.bak "3s/\"$from\"/\"$to\"/" "$repo/$file" && rm "$repo/$file.bak"
  done
}

commit() {
  local repo="$1" message="$2"
  git -C "$repo" add -A
  git -C "$repo" commit -qm "$message"
  git -C "$repo" rev-parse HEAD
}

# decide <repo> <platform> <event> <before> <message> → "run=… rust=… help=…"
decide() {
  local repo="$1" platform="$2" event="$3" before="$4" message="$5" out
  out="$WORK/output-$RANDOM"
  (cd "$repo" && EVENT="$event" BEFORE="$before" MESSAGE="$message" FULL="" GITHUB_SHA="$(git rev-parse HEAD)" \
    GITHUB_OUTPUT="$out" bash "$SCRIPT" "$platform" >/dev/null) || fail "ci-changes.sh $platform failed ($event, $message)"
  tr '\n' ' ' < "$out" | sed 's/ $//'
}

expect() {
  local what="$1" got="$2" wanted="$3"
  [[ "$got" == "$wanted" ]] || fail "$what: got '$got', wanted '$wanted'"
  echo "ok - $what"
}

# 1. A release commit that only bumps the version: the build and the help screenshots run; the Rust checks, the app's tests and
#    the smoke do not (tests=false).
repo="$(new_repo version-only)"
before="$(git -C "$repo" rev-parse HEAD)"
bump_version "$repo"
commit "$repo" "(release) 0.1.1: notes" >/dev/null
expect "version-only release commit (macOS)" "$(decide "$repo" macos push "$before" "(release) 0.1.1: notes")" \
  "run=true rust=false help=true tests=false"
expect "version-only release commit (Windows)" "$(decide "$repo" windows push "$before" "(release) 0.1.1: notes")" \
  "run=true rust=false help=false tests=false"
# Without github.event.before (a dispatch-less local run) the commit's own parent decides.
expect "version-only release commit, no push range" "$(decide "$repo" macos push "" "(release) 0.1.1: notes")" \
  "run=true rust=false help=true tests=false"
# CHANGELOG.md and release/ may come with it.
mkdir -p "$repo/release"
echo notes > "$repo/release/0.1.2-notes.md"
echo '# 0.1.2' > "$repo/CHANGELOG.md"
bump_version "$repo" 0.1.1 0.1.2
before="$(git -C "$repo" rev-parse HEAD)"
commit "$repo" "(release) 0.1.2: notes" >/dev/null
expect "release commit with CHANGELOG.md and release/ notes" "$(decide "$repo" macos push "$before" "(release) 0.1.2: notes")" \
  "run=true rust=false help=true tests=false"

# 2. A release commit that also changes a Rust file keeps the Rust checks.
repo="$(new_repo release-with-rust)"
before="$(git -C "$repo" rev-parse HEAD)"
bump_version "$repo"
echo 'fn main() { println!("hi"); }' > "$repo/native/tauri/src-tauri/src/main.rs"
commit "$repo" "(release) 0.1.1: notes" >/dev/null
expect "release commit with a Rust change" "$(decide "$repo" macos push "$before" "(release) 0.1.1: notes")" \
  "run=true rust=true help=true tests=true"

# 2b. A release commit that moves a Rust file under release/ keeps them: the move removes a Rust path (--no-renames).
repo="$(new_repo release-moving-rust)"
before="$(git -C "$repo" rev-parse HEAD)"
bump_version "$repo"
mkdir -p "$repo/release"
git -C "$repo" mv native/tauri/src-tauri/src/main.rs release/main.rs
commit "$repo" "(release) 0.1.1: notes" >/dev/null
expect "release commit moving a Rust file under release/" "$(decide "$repo" macos push "$before" "(release) 0.1.1: notes")" \
  "run=true rust=true help=true tests=true"

# 3. A release commit whose Cargo.toml bumps a dependency too (only `version = "..."` lines may change) keeps them.
repo="$(new_repo release-with-dependency)"
before="$(git -C "$repo" rev-parse HEAD)"
bump_version "$repo"
sed -i.bak 's/serde = "1.0.0"/serde = "1.0.1"/' "$repo/native/tauri/src-tauri/Cargo.toml" && rm "$repo/native/tauri/src-tauri/Cargo.toml.bak"
commit "$repo" "(release) 0.1.1: notes" >/dev/null
expect "release commit with a dependency bump" "$(decide "$repo" windows push "$before" "(release) 0.1.1: notes")" \
  "run=true rust=true help=false tests=true"

# 4. A version-only release commit pushed together with the release PR's merged commits skips them too: its parent is the
#    PR's tip, whose checks ran them (release.py check refuses any other unpushed commit), so only the release commit's own
#    diff counts.
repo="$(new_repo release-on-top-of-rust)"
before="$(git -C "$repo" rev-parse HEAD)"
echo 'fn main() { println!("hi"); }' > "$repo/native/tauri/src-tauri/src/main.rs"
commit "$repo" "fix: something" >/dev/null
bump_version "$repo"
commit "$repo" "(release) 0.1.1: notes" >/dev/null
expect "release commit pushed with the PR's Rust commit" "$(decide "$repo" macos push "$before" "(release) 0.1.1: notes")" \
  "run=true rust=false help=true tests=false"
# The push range is not read at all, so one that cannot be read (a force-push) changes nothing.
expect "release commit with an unreadable push range" \
  "$(decide "$repo" macos push 1111111111111111111111111111111111111111 "(release) 0.1.1: notes")" "run=true rust=false help=true tests=false"

# 5. A release commit without a parent (nothing to compare) keeps them.
repo="$WORK/root-release"
mkdir -p "$repo"
git -C "$repo" init -q
git -C "$repo" config user.email ci@example.invalid
git -C "$repo" config user.name ci
git -C "$repo" config commit.gpgsign false
echo 0.1.0 > "$repo/VERSION"
commit "$repo" "(release) 0.1.0: first" >/dev/null
expect "release commit without a parent" "$(decide "$repo" macos push "" "(release) 0.1.0: first")" \
  "run=true rust=true help=true tests=true"

# 6. An ordinary push touching native/tauri runs the Rust checks; one touching only the README does not.
repo="$(new_repo push)"
before="$(git -C "$repo" rev-parse HEAD)"
echo 'fn main() { println!("hi"); }' > "$repo/native/tauri/src-tauri/src/main.rs"
commit "$repo" "fix: something" >/dev/null
expect "push touching native/tauri (macOS)" "$(decide "$repo" macos push "$before" "fix: something")" \
  "run=true rust=true help=false tests=true"
expect "push touching native/tauri (Windows)" "$(decide "$repo" windows push "$before" "fix: something")" \
  "run=true rust=true help=false tests=true"
before="$(git -C "$repo" rev-parse HEAD)"
echo '# more notes' >> "$repo/README.md"
commit "$repo" "docs: readme" >/dev/null
expect "push touching only the README" "$(decide "$repo" macos push "$before" "docs: readme")" \
  "run=true rust=false help=false tests=true"

# 7. A pull request builds and tests without the Rust checks (native-tauri.yml runs those) or the help screenshots.
expect "pull request" "$(decide "$repo" macos pull_request "" "")" "run=true rust=false help=false tests=true"

# 8. A dispatch runs everything; the help screenshots unless `full` is false.
expect "workflow_dispatch (macOS)" "$(decide "$repo" macos workflow_dispatch "" "")" "run=true rust=true help=true tests=true"
expect "workflow_dispatch (Windows)" "$(decide "$repo" windows workflow_dispatch "" "")" "run=true rust=true help=false tests=true"

# 9. A pull request's Rust checks are native-tauri.yml's alone, so its pull_request paths take every file rust_paths names: one
#    file under each of rust_paths' entries must match both.
rust_paths="$(sed -n "s/^rust_paths='\(.*\)'$/\1/p" "$SCRIPT")"
[[ -n "$rust_paths" ]] || fail "rust_paths was not found in ci-changes.sh"
tauri_paths="$(awk '/^  pull_request:/ { on = 1; next } on && /^  [a-z_]+:/ { exit } on && /^      - / { print }' \
  "$PROJECT_ROOT/.github/workflows/native-tauri.yml" | sed "s/^      - '\(.*\)'$/\1/")"
[[ -n "$tauri_paths" ]] || fail "native-tauri.yml's pull_request paths were not found"
for file in native/tauri/src-tauri/src/main.rs native/windows/web/src/App.tsx native/windows/other.txt \
  native/contracts/a.json locales/ko.json styles/a/style.json assets/icons/a.png mods/a/b.js docs/help/ko/a.md docs/automation.md \
  scripts/fixtures/a.json scripts/fetch-ghosttykit.sh scripts/ci-changes.sh VERSION \
  .github/workflows/native-windows.yml .github/workflows/native-macos.yml; do
  grep -Eq "$rust_paths" <<<"$file" || fail "$file is not in ci-changes.sh's rust_paths (update this list with it)"
  covered=false
  while IFS= read -r pattern; do
    # GitHub's ** and * both stand for any characters here; the paths use no other glob.
    glob="${pattern//\*\*/*}"
    # shellcheck disable=SC2053
    if [[ "$file" == $glob ]]; then covered=true; break; fi
  done <<<"$tauri_paths"
  [[ "$covered" == true ]] || fail "native-tauri.yml's pull_request paths miss $file, which ci-changes.sh's rust_paths names"
done
echo "ok - native-tauri.yml's pull_request paths cover rust_paths"

# 10. tests=false skips only checks the release PR passed: native-macos.yml still runs macos-smoke for the help screenshots (the
#     help site's pictures come from the release commit), and that capture never waits on tests (MC-320).
macos_workflow="$PROJECT_ROOT/.github/workflows/native-macos.yml"
smoke_if="$(awk '/^  macos-smoke:/ { on = 1; next } on && /^    if: / { print; exit }' "$macos_workflow")"
[[ "$smoke_if" == *"outputs.help == 'true'"* ]] || fail "native-macos.yml's macos-smoke does not run for the help capture alone: $smoke_if"
capture_if="$(awk '/- name: Capture help screenshots/ { on = 1; next } on && /^        if: / { print; exit }' "$macos_workflow")"
[[ -n "$capture_if" && "$capture_if" != *"outputs.tests"* ]] || fail "native-macos.yml's help capture depends on tests: $capture_if"
echo "ok - native-macos.yml takes the help screenshots whatever tests says"

# 11. native-tauri.yml's Tauri job restores the Rust cache rust-cache.yml saves on main only while both name the same shared key and
#     set the same variables rust-cache hashes into the key (CARGO_*, RUST*, CC*, CFLAGS, CXX*, CMAKE*), MC-321.
tauri_job() { awk '/^  tauri:/ { on = 1; print; next } on && /^  [a-z][a-z_-]*:/ { exit } on { print }' "$PROJECT_ROOT/.github/workflows/native-tauri.yml"; }
hashed_env() { grep -Eo '^ +(CARGO|RUST|CC|CFLAGS|CXX|CMAKE)[A-Z_]*: .*' | sed 's/^ *//' | sort -u; }
warm="$PROJECT_ROOT/.github/workflows/rust-cache.yml"
tauri_key="$(tauri_job | grep -Eo 'shared-key: .*' || true)"
[[ -n "$tauri_key" && "$tauri_key" == "$(grep -Eo 'shared-key: .*' "$warm")" ]] \
  || fail "native-tauri.yml's Tauri job ($tauri_key) and rust-cache.yml do not share one rust-cache key"
[[ "$(tauri_job | hashed_env)" == "$(hashed_env < "$warm")" ]] \
  || fail "native-tauri.yml's Tauri job and rust-cache.yml set different CARGO_*/RUST* variables, so their cache keys differ"
echo "ok - rust-cache.yml warms the key native-tauri.yml's Tauri job restores"

echo "PASS: ci-changes.sh skips the Rust checks, the tests and the smoke only for a release commit that bumps the version and nothing else"
