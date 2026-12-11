#!/bin/bash
# Usage (a workflow's `changes` job): bash scripts/ci-changes.sh macos|windows
#
# Writes to $GITHUB_OUTPUT whether this run builds and tests that platform (`run`), whether it runs the shared Rust crates'
# fmt, clippy and tests on it (`rust`), whether it captures the help screenshots (`help`, macOS only), and whether it runs the
# app's tests and smoke again (`tests`: false only where `rust` is false for a release commit that only bumps the version, below):
#   - workflow_dispatch: everything; help unless the `full` input is false (release.py dispatches a full run
#     when the build commit's push run skipped the build).
#   - pull_request: run, no help, no rust (native-tauri.yml runs the Rust checks on pull requests).
#   - push of a release commit ("(release) x.y.z: ..."): run and help (the help site's pictures come from it). rust only when
#     the release commit itself changes more than the version. Its parent is the release PR's tip, whose checks ran the Rust
#     checks on that tree (release.py check refuses unpushed commits unless HEAD is origin/release/<version> and that PR's
#     checks all passed), so the PR's merged commits arriving in the same push do not count. The release commit only bumps
#     VERSION, the app's version line in native/tauri/src-tauri/Cargo.toml and native/tauri/Cargo.lock (CHANGELOG.md and
#     release/ may come with it). Any other file, a Cargo line other than a `version = "..."` one, or a parent that cannot be
#     read keeps rust. The same release commit sets tests=false too (MC-320): its release PR passed native-macos.yml's
#     macos-tests and the smoke on the same tree, and nothing they check reads the version (the smoke's update steps use a
#     fixture's 9.9.9 against 0.1.0). The build, the help screenshots and notarization still run, as before.
#   - any other push: no help, and the platform is skipped when every changed file belongs to the other one only
#     (macOS: native/windows/ except native/windows/web/, the page both OSes ship, and relay/; Windows: relay/).
#     rust runs with the platform when a changed file is one the Rust workspace builds, tests or reads (native/tauri, the page,
#     native/contracts, locales, styles, assets, mods, docs/help, docs/automation.md (a test reads its example), scripts/fixtures,
#     libghostty's fetch, VERSION, the two workflows and this script). Anything else, or a push whose range cannot be read (a
#     force-push), runs both.
# The two workflows run on pushes to main only: a pull request's Rust checks are native-tauri.yml's, whose pull_request
# paths are rust_paths below.
# Env: EVENT, BEFORE (github.event.before), MESSAGE (the head commit's message), FULL (the dispatch input), GITHUB_SHA.
set -euo pipefail

platform="${1:?macos or windows}"
case "$platform" in
  # other: the other platform's files; shared: files under `other` that this platform ships too.
  macos) other='^(native/windows/|relay/)'; shared='^native/windows/web/' ;;
  windows) other='^(relay/)'; shared='^$' ;;
  *) echo "unknown platform $platform" >&2; exit 2 ;;
esac
# native-tauri.yml's pull_request paths cover the same files (scripts/tests/test-ci-changes.sh checks it).
rust_paths='^(native/(tauri|windows|contracts)/|locales/|styles/|assets/|mods/|docs/help/|docs/automation\.md$|scripts/fixtures/|scripts/fetch-ghosttykit\.sh$|scripts/ci-changes\.sh$|VERSION$|\.github/workflows/native-(windows|macos)\.yml$)'
# What a release commit may change and still skip the Rust checks (see the header).
version_only='^(VERSION|CHANGELOG\.md|native/tauri/Cargo\.lock|native/tauri/src-tauri/Cargo\.toml|release/.+)$'
run=true
rust=true
help=false
tests=true

# Whether the pushed release commit itself only bumps the version (against its parent, the release PR's tested tip).
only_version_bump() {
  # The changes job checks out the whole history, so the parent is there unless something went wrong.
  git cat-file -e "${GITHUB_SHA}~1^{commit}" 2>/dev/null || return 1
  local files changed
  # --no-renames: a moved file shows both paths, so a Rust file moved under release/ still counts as a Rust change.
  files="$(git diff --no-renames --name-only "${GITHUB_SHA}~1" "$GITHUB_SHA")" || return 1
  if grep -Evq "$version_only" <<<"$files"; then
    return 1
  fi
  # In the Cargo files only `version = "..."` lines may change (a dependency's bump stays a Rust change).
  changed="$(git diff -U0 "${GITHUB_SHA}~1" "$GITHUB_SHA" -- native/tauri/Cargo.lock native/tauri/src-tauri/Cargo.toml)" || return 1
  changed="$(grep -E '^[+-]' <<<"$changed" | grep -Ev '^(\+\+\+|---) ' | grep -Ev '^[+-]version = "[^"]*"$' || true)"
  [[ -z "$changed" ]]
}

case "${EVENT:-push}" in
  workflow_dispatch)
    [[ "${FULL:-true}" != "false" ]] && help=true
    ;;
  pull_request)
    rust=false
    ;;
  *)
    if [[ "${MESSAGE:-}" == "(release) "* ]]; then
      help=true
      if only_version_bump; then
        rust=false
        tests=false
      fi
    elif [[ -n "${BEFORE:-}" && ! "${BEFORE}" =~ ^0+$ ]] && git cat-file -e "${BEFORE}^{commit}" 2>/dev/null; then
      files="$(git diff --name-only "$BEFORE" "$GITHUB_SHA")"
      if [[ -n "$files" ]]; then
        mine="$( { grep -Ev "$other" <<<"$files" || true; grep -E "$shared" <<<"$files" || true; } )"
        if [[ -z "$mine" ]]; then
          run=false
        fi
        if ! grep -Eq "$rust_paths" <<<"$mine"; then
          rust=false
        fi
      fi
    fi
    ;;
esac

[[ "$run" == true ]] || rust=false
[[ "$platform" == macos ]] || help=false
echo "$platform: run=$run rust=$rust help=$help tests=$tests (event ${EVENT:-push})"
{
  echo "run=$run"
  echo "rust=$rust"
  echo "help=$help"
  echo "tests=$tests"
} >> "${GITHUB_OUTPUT:-/dev/stdout}"
