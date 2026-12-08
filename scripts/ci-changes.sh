#!/bin/bash
# Usage (a workflow's `changes` job): bash scripts/ci-changes.sh macos|windows
#
# Writes to $GITHUB_OUTPUT whether this run builds and tests that platform (`run`), whether it runs the shared Rust crates'
# fmt, clippy and tests on it (`rust`), and whether it captures the help screenshots (`help`, macOS only):
#   - workflow_dispatch: everything; help unless the `full` input is false (release.py dispatches a full run
#     when the build commit's push run skipped the build).
#   - pull_request: run, no help, no rust (native-tauri.yml runs the Rust checks on pull requests).
#   - push of a release commit ("(release) x.y.z: ..."): run and help (the help site's pictures come from it). rust only when
#     the push changes more than the version: the release PR (the release skill's step 0) ran the Rust checks on the same tree,
#     and the release commit only bumps VERSION, the app's version line in native/tauri/src-tauri/Cargo.toml and
#     native/tauri/Cargo.lock (CHANGELOG.md and release/ may come with it). Any other file, a Cargo line other than a
#     `version = "..."` one, or a commit whose parent or push range cannot be read keeps rust.
#   - any other push: no help, and the platform is skipped when every changed file belongs to the other one only
#     (macOS: native/windows/ except native/windows/web/, the page both OSes ship, and relay/; Windows: relay/).
#     rust runs with the platform when a changed file is one the Rust workspace builds, tests or reads (native/tauri, the page,
#     native/contracts, locales, styles, assets, mods, docs/help, scripts/fixtures,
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
rust_paths='^(native/(tauri|windows|contracts)/|locales/|styles/|assets/|mods/|docs/help/|scripts/fixtures/|scripts/fetch-ghosttykit\.sh$|scripts/ci-changes\.sh$|VERSION$|\.github/workflows/native-(windows|macos)\.yml$)'
# What a release commit may change and still skip the Rust checks (see the header).
version_only='^(VERSION|CHANGELOG\.md|native/tauri/Cargo\.lock|native/tauri/src-tauri/Cargo\.toml|release/.+)$'
run=true
rust=true
help=false

# Whether the pushed release commit, and everything else the push brought, only bumps the version.
only_version_bump() {
  # The changes job checks out the whole history, so the parent is there unless something went wrong.
  git cat-file -e "${GITHUB_SHA}~1^{commit}" 2>/dev/null || return 1
  local ranges=("${GITHUB_SHA}~1")
  if [[ -n "${BEFORE:-}" && ! "${BEFORE}" =~ ^0+$ ]]; then
    git cat-file -e "${BEFORE}^{commit}" 2>/dev/null || return 1
    ranges+=("$BEFORE")
  fi
  local base files changed
  for base in "${ranges[@]}"; do
    files="$(git diff --name-only "$base" "$GITHUB_SHA")" || return 1
    if grep -Evq "$version_only" <<<"$files"; then
      return 1
    fi
    # In the Cargo files only `version = "..."` lines may change (a dependency's bump stays a Rust change).
    changed="$(git diff -U0 "$base" "$GITHUB_SHA" -- native/tauri/Cargo.lock native/tauri/src-tauri/Cargo.toml)" || return 1
    changed="$(grep -E '^[+-]' <<<"$changed" | grep -Ev '^(\+\+\+|---) ' | grep -Ev '^[+-]version = "[^"]*"$' || true)"
    if [[ -n "$changed" ]]; then
      return 1
    fi
  done
  return 0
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
echo "$platform: run=$run rust=$rust help=$help (event ${EVENT:-push})"
{
  echo "run=$run"
  echo "rust=$rust"
  echo "help=$help"
} >> "${GITHUB_OUTPUT:-/dev/stdout}"
