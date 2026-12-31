//! MC-599: what a folder on the far side would make an agent run by itself, read in one round trip. The script only reads; mighty-run
//! `repo_config::remote` turns its answer into the same scan a local folder gets, so the rules stay one place's.
//!
//! The answer is one record a line, a letter and then hex: names and contents from the far side are untrusted, and hex cannot break a
//! line, a quote or a terminal. `E` ends it: an answer without it was cut, and counts as not read.
//!
//! - `D` the folder's real path, `H` the home, `C` / `X` Claude Code's and Codex's own folders, `G` the repository's root, `M` the main
//!   checkout of a worktree.
//! - `F <path> <content>` a file (one with front matter to its closing line, MC-606), `R <path>` one that is there but was not read, `I <path>` an `AGENTS.md`.
//! - `L <path>` a place that a list of Antigravity's plugins names and that was looked at, whatever was there.
//! - `T <text>` the project headers and trust levels of Codex's own settings; nothing else of that file leaves the machine.

use super::command::quote_dir;

/// A file larger than this is not sent: it counts as found, and cannot be allowed.
pub const MAXIMUM_FILE_BYTES: usize = 512 * 1024;
/// The most the whole answer may be; a longer one counts as not read.
pub const MAXIMUM_ANSWER_BYTES: usize = 8 * 1024 * 1024;
/// The skill, command, agent or rule files looked at in one folder, and the entries of any kind walked past for them. More counts as not
/// read, there as here.
pub const MAXIMUM_SKILL_FILES: usize = 4_000;
pub const MAXIMUM_ENTRIES: usize = 50_000;
/// The far side gives up on its own after this many seconds.
pub const DEADLINE_SECONDS: u32 = 15;

/// MC-606: from the bytes of each file (written by `od`, after the names), those of a file that may begin with front matter, to its closing
/// line: what mighty-run's `repo_config::front_matter` does here (`candidate`, `end`), byte for byte. Which of them hold something is
/// decided there, for both. A `!` is a file that was not read, a `=` the end of one.
const FRONT_MATTER: &str = r#"
function put() { printf "F %s %s", p[i], b; b = ""; s = 2 }
/^=/ {
if (i) { if (s == 2) print ""; if (bad || (s == 2 && !shut && k > max)) print "R " p[i] }
i++; k = s = shut = bad = opened = dash = 0; l = b = ""; next
}
/^!/ { bad = 1; next }
!i { for (j = 1; j <= NF; j++) if ($j == "00") c++; else p[c + 1] = p[c + 1] $j; next }
s == 3 || shut { next }
{
o = ""
for (j = 1; j <= NF; j++) {
t = $j; k++
if (s == 2) o = o t
else {
b = b t
if (s == 1) { if (t == "2d" || t == "00") put(); else { s = 3; next } }
else if (t >= "21" && t <= "7e") { if (t == "2d") s = 1; else { s = 3; next } }
else if (k == 65536) put()
}
if (t == "0a") {
if (opened && k <= 65536 && (l == "2d2d2d" || l == "2d2d2d0d")) { shut = 1; break }
if (dash) opened = 1
l = ""; dash = 0
} else { if (length(l) < 10) l = l t; if (t == "2d") dash = 1 }
}
printf "%s", o
}
"#;

/// How a file is sent. The shells that `find` starts get these too, so no `'` is in them.
const SENDING: &str = r#"h() { LC_ALL=C od -An -v -tx1 | tr -d " \t\n"; }
n() { printf "%s " "$1"; printf %s "$2" | h; echo; }
f() {
for q do
[ -e "$q" ] || continue
if [ -f "$q" ] && [ -r "$q" ] && [ "$(wc -c < "$q")" -le "$max" ]; then
printf "F "; printf %s "$q" | h; printf " "; h < "$q"; echo
else n R "$q"; fi
done
}
m() {
{
printf "%s\000" "$@" | od -An -v -tx1; echo "="
for q do od -An -v -tx1 -N "$((max + 1))" "$q" || echo "!"; echo "="; done
} 2>/dev/null | LC_ALL=C awk -v max="$max" "$A"
}
"#;

/// `under`: the files below a folder that a pattern names (for awk, and for `find`), sent with `f` or `m`; the folder as not read when
/// there are too many.
const COMMON: &str = r#"under() {
[ -d "$1" ] || return 0
if find -L "$1" -maxdepth 7 2>/dev/null | LC_ALL=C awk -v w="$2" -v files="$files" -v entries="$entries" '
NR > entries + 1 || c > files { exit } $0 ~ w { c++ } END { exit (NR > entries + 1 || c > files) }'; then
find -L "$1" -maxdepth 7 -type f -name "$3" -exec sh -c "$W$4"' "$@"' sh {} + 2>/dev/null || n R "$1"
else n R "$1"; fi
}
up() {
a=$d
while :; do
b=$a; [ "$b" = / ] && b=
"$1" "$b"
[ "$a" = "$2" ] && break
[ "$a" = / ] && break
a=${a%/*}; [ -n "$a" ] || a=/
done
}
top() { if [ -z "$r" ] && { [ -e "$1/.git" ] || [ -h "$1/.git" ]; }; then r=${1:-/}; fi; }
place() {
d=$(pwd -P; echo x); d=${d%??}
n D "$d"
(cd ~ 2>/dev/null && t=$(pwd -P; echo x) && n H "${t%??}")
r= m=
up top /
[ -n "$r" ] || return 0
n G "$r"
[ -f "$r/.git" ] || return 0
g=$(head -c 8192 "$r/.git" | sed -n '1s/^gitdir:[[:space:]]*//p')
[ -n "$g" ] || return 0
case $g in /*) ;; *) g=$r/$g ;; esac
[ -f "$g/commondir" ] || return 0
c=$(head -c 8192 "$g/commondir")
case $c in /*) ;; *) c=$g/$c ;; esac
c=$(cd "$c" 2>/dev/null && pwd -P && echo x); c=${c%??}
case $c in */.git) m=${c%/.git}; n M "${m:-/}" ;; esac
}
"#;

const CLAUDE: &str = r#"mcp() { f "$1/.mcp.json"; }
skills() {
under "$1/.claude/skills" "/[sS][kK][iI][lL][lL][.][mM][dD]$" "[sS][kK][iI][lL][lL].[mM][dD]" m
for k in commands agents; do under "$1/.claude/$k" "[^/][.][mM][dD]$" "?*.[mM][dD]" m; done
}
look() {
[ -n "$CLAUDE_CONFIG_DIR" ] && n C "$CLAUDE_CONFIG_DIR"
f "${d%/}/.claude/settings.json"
f "${d%/}/.claude/settings.local.json"
[ -n "$r" ] && [ "$r" != "$d" ] && f "${r%/}/.claude/settings.local.json"
[ -n "$m" ] && f "$m/.claude/settings.local.json"
up mcp /
up skills "${r:-$d}"
[ -n "$m" ] && skills "$m"
}
"#;

const CODEX: &str = r#"layer() {
f "$1/.codex/config.toml"
f "$1/.codex/hooks.json"
under "$1/.codex/rules" "[^/][.]rules$" "?*.rules" f
[ -f "$1/AGENTS.md" ] && n I "$1/AGENTS.md"
}
look() {
up layer "${r:-$d}"
x=${CODEX_HOME:-$HOME/.codex}
n X "$x"
printf 'T '
awk '/^[ \t]*\[/ { s = ($0 ~ /^[ \t]*\[projects\./); if (s) print; next } s && /^[ \t]*trust_level[ \t]*=/' "$x/config.toml" 2>/dev/null | h
echo
}
"#;

/// MC-604: its root is not every `.git` (mighty-run `repo_config::antigravity`). A list of plugins is read for its paths alone: one written
/// so that this misses it was not looked at (`L`), and counts as not read.
const ANTIGRAVITY: &str = r#"top() { if [ -z "$r" ] && { [ -f "$1/.git" ] || [ -e "$1/.git/HEAD" ] || [ -d "$1/.jj" ]; }; then r=${1:-/}; fi; }
k() { if [ -d "$1" ] && { [ ! -r "$1" ] || [ ! -x "$1" ]; }; then n R "$1"; fi; }
l() {
k "$2"
for q in "$2"/* "$2"/.[!.]* "$2"/..?*; do [ -e "$q" ] && "$1" "$q"; done
return 0
}
matter() {
[ -e "$1" ] || return 0
if [ -f "$1" ]; then m "$1"; else n R "$1"; fi
}
side() { f "$1/sidecar.json"; }
skill() { matter "$1/SKILL.md"; }
agent() {
case $1 in *.md) matter "$1" ;; esac
matter "$1/agent.md"
f "$1/agent.json"
}
things() {
[ -d "$1" ] || return 0
k "$1"
f "$1/mcp_config.json"
f "$1/hooks.json"
l side "$1/sidecars"
l skill "$1/skills"
l agent "$1/agents"
}
named() {
n L "$1"
if [ -f "$1" ]; then plugins "$1" "$2" $(($3 + 1)); return 0; fi
[ -d "$1" ] || return 0
things "$1"
l things "$1"
}
plugins() {
[ -e "$1" ] || return 0
f "$1"
[ -f "$1" ] && [ -r "$1" ] && [ "$3" -le 5 ] || return 0
LC_ALL=C tr '\n\r\t' '   ' < "$1" | LC_ALL=C grep -o '"[pP][aA][tT][hH]" *: *"[^"\]*"' |
LC_ALL=C sed 's/^"[^"]*" *: *"//;s/"$//;s:/*$::' | while IFS= read -r p; do
a=${1%/*}
case $p in
/*) named "$p" "$2" "$3" ;;
"~/"*) named "$o/${p#??}" "$2" "$3" ;;
*) for b in "$2" "${r:-$d}" "$a" "${a%/*}"; do
b=${b%/}
if [ -n "$p" ]; then named "$b/$p" "$2" "$3"; else named "$b" "$2" "$3"; fi
done ;;
esac
done
}
layers() {
for t in .agents .agent _agents _agent; do
things "$1/$t"
l things "$1/$t/plugins"
plugins "$1/$t/plugins.json" "$1" 0
done
}
look() {
o=$(cd ~ 2>/dev/null && pwd -P)
up layers "${r:-$d}"
}
"#;

/// The script (for [`super::command::sh`]) that reads what `provider` (`codex`, `gemini`, else Claude Code) would take from `dir`.
pub fn scan_script(dir: &str, provider: &str) -> String {
    format!(
        "max={MAXIMUM_FILE_BYTES} files={MAXIMUM_SKILL_FILES} entries={MAXIMUM_ENTRIES}\nA='{FRONT_MATTER}'\nW='{SENDING}'\n\
         export max A\neval \"$W\"\n{COMMON}{}work() {{\ncd {} || exit 3\nplace\nlook\necho E\n}}\nwork &\np=$!\n\
         ( sleep {DEADLINE_SECONDS}; kill -KILL $p ) >/dev/null 2>&1 &\nk=$!\nwait $p\nc=$?\nkill $k 2>/dev/null\nexit $c",
        match provider {
            "codex" => CODEX,
            "gemini" => ANTIGRAVITY,
            _ => CLAUDE,
        },
        quote_dir(dir),
    )
}

/// `sh -c`'s script for a Codex whose folder was not read: every folder from the one it starts in up to `/` is named as not trusted,
/// as only the far side knows their real paths; Codex's own arguments follow.
pub const UNTRUSTED_CODEX: &str = r#"d=$(pwd -P)
t=
while :; do
q=$(printf '%s' "$d" | sed 's/[\\"]/\\&/g')
t="$t\"$q\"={trust_level=\"untrusted\"},"
[ "$d" = / ] && break
d=${d%/*}; [ -n "$d" ] || d=/
done
exec codex -c "projects={${t%,}}" "$@""#;
