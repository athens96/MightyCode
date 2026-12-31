//! MC-587: every script an app has written as `~/.local/bin/mighty`, oldest first, byte for byte without the newline that ends the file
//! ([`APP`](super::APP) where the app's path went). Never edit one: an installed script is the app's own only when it is one of these.

/// The current [`SCRIPT`](super::SCRIPT) is the last; a changed one is added after it.
pub const WRITTEN: [&str; 9] = [
    // 2026-11-09, the Swift app as Mighty Claude.
    r#"#!/bin/sh
# Mighty Claude: open a folder (default: the current one) as a workspace,
# with an optional request put in the composer (never sent).
#   mighty                 open this folder
#   mighty ../other        open another folder
#   mighty "fix the tests" open this folder with a request
dir="$PWD"
if [ $# -gt 0 ] && [ -d "$1" ]; then dir="$(cd "$1" && pwd)"; shift; fi
enc() { osascript -l JavaScript -e 'function run(a) { return encodeURIComponent(a[0]) }' "$1"; }
url="mightyclaude://open?path=$(enc "$dir")"
if [ $# -gt 0 ]; then url="$url&prompt=$(enc "$*")"; fi
exec open "$url""#,
    // 2026-11-10, renamed, with the link's old scheme.
    r#"#!/bin/sh
# Mighty Code: open a folder (default: the current one) as a workspace,
# with an optional request put in the composer (never sent).
#   mighty                 open this folder
#   mighty ../other        open another folder
#   mighty "fix the tests" open this folder with a request
dir="$PWD"
if [ $# -gt 0 ] && [ -d "$1" ]; then dir="$(cd "$1" && pwd)"; shift; fi
enc() { osascript -l JavaScript -e 'function run(a) { return encodeURIComponent(a[0]) }' "$1"; }
url="mightyclaude://open?path=$(enc "$dir")"
if [ $# -gt 0 ]; then url="$url&prompt=$(enc "$*")"; fi
exec open "$url""#,
    // 2026-11-10, the new scheme; the first Rust app wrote the same.
    r#"#!/bin/sh
# Mighty Code: open a folder (default: the current one) as a workspace,
# with an optional request put in the composer (never sent).
#   mighty                 open this folder
#   mighty ../other        open another folder
#   mighty "fix the tests" open this folder with a request
dir="$PWD"
if [ $# -gt 0 ] && [ -d "$1" ]; then dir="$(cd "$1" && pwd)"; shift; fi
enc() { osascript -l JavaScript -e 'function run(a) { return encodeURIComponent(a[0]) }' "$1"; }
url="mightycode://open?path=$(enc "$dir")"
if [ $# -gt 0 ]; then url="$url&prompt=$(enc "$*")"; fi
exec open "$url""#,
    // 2026-11-21, `--` guards.
    r#"#!/bin/sh
# Mighty Code: open a folder (default: the current one) as a workspace,
# with an optional request put in the composer (never sent).
#   mighty                 open this folder
#   mighty ../other        open another folder
#   mighty "fix the tests" open this folder with a request
dir="$PWD"
if [ $# -gt 0 ] && [ -d "$1" ]; then case "$1" in -*) dir="$(CDPATH= cd -- "./$1" && pwd)" ;; *) dir="$(CDPATH= cd -- "$1" && pwd)" ;; esac; shift; fi
enc() { osascript -l JavaScript -e 'function run(a) { return encodeURIComponent(a[0]) }' -- "$1"; }
url="mightycode://open?path=$(enc "$dir")"
if [ $# -gt 0 ]; then url="$url&prompt=$(enc "$*")"; fi
exec open "$url""#,
    // 2026-11-23 (MC-9), the control commands.
    r#"#!/bin/sh
# Mighty Code: open a folder (default: the current one) as a workspace,
# with an optional request put in the composer (never sent).
#   mighty                 open this folder
#   mighty ../other        open another folder
#   mighty "fix the tests" open this folder with a request
#   mighty status          control the running app (mighty --help)
app="${MIGHTY_CODE_APP:-@APP@}"
case "$1" in status|workspace|pane|agent|events|--profile|--help|-h)
  [ -x "$app" ] || { echo "mighty: $app is not there; install the shell command again from Mighty Code" >&2; exit 1; }
  exec "$app" --cli "$@" ;;
esac
dir="$PWD"
if [ $# -gt 0 ] && [ -d "$1" ]; then case "$1" in -*) dir="$(CDPATH= cd -- "./$1" && pwd)" ;; *) dir="$(CDPATH= cd -- "$1" && pwd)" ;; esac; shift; fi
enc() { osascript -l JavaScript -e 'function run(a) { return encodeURIComponent(a[0]) }' -- "$1"; }
url="mightycode://open?path=$(enc "$dir")"
if [ $# -gt 0 ]; then url="$url&prompt=$(enc "$*")"; fi
exec open "$url""#,
    // 2026-11-23 (MC-3), `server`.
    r#"#!/bin/sh
# Mighty Code: open a folder (default: the current one) as a workspace,
# with an optional request put in the composer (never sent).
#   mighty                 open this folder
#   mighty ../other        open another folder
#   mighty "fix the tests" open this folder with a request
#   mighty status          control the running app (mighty --help)
app="${MIGHTY_CODE_APP:-@APP@}"
case "$1" in status|workspace|pane|agent|events|server|--profile|--help|-h)
  [ -x "$app" ] || { echo "mighty: $app is not there; install the shell command again from Mighty Code" >&2; exit 1; }
  exec "$app" --cli "$@" ;;
esac
dir="$PWD"
if [ $# -gt 0 ] && [ -d "$1" ]; then case "$1" in -*) dir="$(CDPATH= cd -- "./$1" && pwd)" ;; *) dir="$(CDPATH= cd -- "$1" && pwd)" ;; esac; shift; fi
enc() { osascript -l JavaScript -e 'function run(a) { return encodeURIComponent(a[0]) }' -- "$1"; }
url="mightycode://open?path=$(enc "$dir")"
if [ $# -gt 0 ]; then url="$url&prompt=$(enc "$*")"; fi
exec open "$url""#,
    // 2026-11-25 (MC-65, MC-66), `bot` and `event`.
    r#"#!/bin/sh
# Mighty Code: open a folder (default: the current one) as a workspace,
# with an optional request put in the composer (never sent).
#   mighty                 open this folder
#   mighty ../other        open another folder
#   mighty "fix the tests" open this folder with a request
#   mighty status          control the running app (mighty --help)
app="${MIGHTY_CODE_APP:-@APP@}"
case "$1" in status|workspace|pane|agent|events|server|bot|event|--profile|--help|-h)
  [ -x "$app" ] || { echo "mighty: $app is not there; install the shell command again from Mighty Code" >&2; exit 1; }
  exec "$app" --cli "$@" ;;
esac
dir="$PWD"
if [ $# -gt 0 ] && [ -d "$1" ]; then case "$1" in -*) dir="$(CDPATH= cd -- "./$1" && pwd)" ;; *) dir="$(CDPATH= cd -- "$1" && pwd)" ;; esac; shift; fi
enc() { osascript -l JavaScript -e 'function run(a) { return encodeURIComponent(a[0]) }' -- "$1"; }
url="mightycode://open?path=$(enc "$dir")"
if [ $# -gt 0 ]; then url="$url&prompt=$(enc "$*")"; fi
exec open "$url""#,
    // 2026-11-28 (MC-118), `loop`.
    r#"#!/bin/sh
# Mighty Code: open a folder (default: the current one) as a workspace,
# with an optional request put in the composer (never sent).
#   mighty                 open this folder
#   mighty ../other        open another folder
#   mighty "fix the tests" open this folder with a request
#   mighty status          control the running app (mighty --help)
app="${MIGHTY_CODE_APP:-@APP@}"
case "$1" in status|workspace|pane|agent|events|server|bot|event|loop|--profile|--help|-h)
  [ -x "$app" ] || { echo "mighty: $app is not there; install the shell command again from Mighty Code" >&2; exit 1; }
  exec "$app" --cli "$@" ;;
esac
dir="$PWD"
if [ $# -gt 0 ] && [ -d "$1" ]; then case "$1" in -*) dir="$(CDPATH= cd -- "./$1" && pwd)" ;; *) dir="$(CDPATH= cd -- "$1" && pwd)" ;; esac; shift; fi
enc() { osascript -l JavaScript -e 'function run(a) { return encodeURIComponent(a[0]) }' -- "$1"; }
url="mightycode://open?path=$(enc "$dir")"
if [ $# -gt 0 ]; then url="$url&prompt=$(enc "$*")"; fi
exec open "$url""#,
    // 2026-11-30, `--profile=…`: the current one.
    r#"#!/bin/sh
# Mighty Code: open a folder (default: the current one) as a workspace,
# with an optional request put in the composer (never sent).
#   mighty                 open this folder
#   mighty ../other        open another folder
#   mighty "fix the tests" open this folder with a request
#   mighty status          control the running app (mighty --help)
app="${MIGHTY_CODE_APP:-@APP@}"
case "$1" in status|workspace|pane|agent|events|server|bot|event|loop|--profile|--profile=*|--help|-h)
  [ -x "$app" ] || { echo "mighty: $app is not there; install the shell command again from Mighty Code" >&2; exit 1; }
  exec "$app" --cli "$@" ;;
esac
dir="$PWD"
if [ $# -gt 0 ] && [ -d "$1" ]; then case "$1" in -*) dir="$(CDPATH= cd -- "./$1" && pwd)" ;; *) dir="$(CDPATH= cd -- "$1" && pwd)" ;; esac; shift; fi
enc() { osascript -l JavaScript -e 'function run(a) { return encodeURIComponent(a[0]) }' -- "$1"; }
url="mightycode://open?path=$(enc "$dir")"
if [ $# -gt 0 ]; then url="$url&prompt=$(enc "$*")"; fi
exec open "$url""#,
];
