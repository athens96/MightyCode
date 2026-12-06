#!/bin/bash
# Install the Claude Code skill set the Mighty Code team works with.
#
#   bash scripts/claude/install-skills.sh               # everything
#   bash scripts/claude/install-skills.sh --dry-run     # print the commands only
#   bash scripts/claude/install-skills.sh --only mighty-workflow,gstack
#   bash scripts/claude/install-skills.sh --from-checkout   # our marketplace from this checkout, not GitHub
#
# Our own skills come from this repository's marketplace (.claude-plugin/marketplace.json). The others are
# installed from where their authors publish them; nothing third-party is copied into this repository.
# Already added marketplaces, installed plugins and an existing gstack are left as they are.
# Docs: docs/team-skills.md
set -euo pipefail

DRY_RUN=0
FROM_CHECKOUT=0
SCOPE=user
ONLY=""

usage() {
  sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
  echo
  echo "Options: --dry-run, --only <names>, --from-checkout, --scope user|project|local (default: user)"
  echo "Names: mighty-workflow, oh-my-claudecode, ouroboros, pstack, gstack"
}

while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) DRY_RUN=1 ;;
    --from-checkout) FROM_CHECKOUT=1 ;;
    --scope) SCOPE="${2:?--scope needs a value}"; shift ;;
    --only) ONLY="${2:?--only needs a value}"; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

case "$SCOPE" in user|project|local) ;; *) echo "--scope must be user, project or local" >&2; exit 2 ;; esac

REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUR_MARKETPLACE="athens96/MightyCode"
[ "$FROM_CHECKOUT" = 1 ] && OUR_MARKETPLACE="$REPO_ROOT"

# name | marketplace name | marketplace source | plugin id
PLUGINS=(
  "mighty-workflow|mightycode|$OUR_MARKETPLACE|mighty-workflow@mightycode"
  "oh-my-claudecode|omc|https://github.com/Yeachan-Heo/oh-my-claudecode.git|oh-my-claudecode@omc"
  "ouroboros|ouroboros|Q00/ouroboros|ouroboros@ouroboros"
  "pstack|cursor-plugins|cursor/plugins|pstack@cursor-plugins"
)
GSTACK_REPO="https://github.com/garrytan/gstack.git"
GSTACK_DIR="$HOME/.claude/skills/gstack"

wanted() {
  [ -z "$ONLY" ] && return 0
  case ",$ONLY," in *",$1,"*) return 0 ;; *) return 1 ;; esac
}

run() {
  printf '+ %s\n' "$*"
  [ "$DRY_RUN" = 1 ] || "$@"
}

if ! command -v claude >/dev/null 2>&1; then
  echo "Claude Code (the claude command) is not installed: https://code.claude.com/docs" >&2
  exit 1
fi

MARKETPLACES="$(claude plugin marketplace list --json 2>/dev/null || echo '[]')"
INSTALLED="$(claude plugin list --json 2>/dev/null || echo '[]')"

has_marketplace() {
  printf '%s' "$MARKETPLACES" | python3 -c 'import json,sys; sys.exit(0 if any(m.get("name")==sys.argv[1] for m in json.load(sys.stdin)) else 1)' "$1"
}
has_plugin() {
  printf '%s' "$INSTALLED" | python3 -c 'import json,sys; sys.exit(0 if any(p.get("id")==sys.argv[1] for p in json.load(sys.stdin)) else 1)' "$1"
}

for entry in "${PLUGINS[@]}"; do
  IFS='|' read -r name market source id <<<"$entry"
  wanted "$name" || continue
  echo "== $name"
  if has_marketplace "$market"; then
    echo "   marketplace $market: already added"
  elif [ "$market" = mightycode ] && [ "$FROM_CHECKOUT" = 0 ]; then
    # The repository is large; check out only the marketplace and the plugins.
    run claude plugin marketplace add "$source" --scope "$SCOPE" --sparse .claude-plugin claude-plugins
  else
    run claude plugin marketplace add "$source" --scope "$SCOPE"
  fi
  if has_plugin "$id"; then
    echo "   $id: already installed (update with: claude plugin update $id)"
  else
    run claude plugin install "$id" --scope "$SCOPE"
  fi
done

if wanted gstack; then
  echo "== gstack"
  if [ -e "$GSTACK_DIR" ]; then
    echo "   already installed at $GSTACK_DIR (update with /gstack-upgrade in Claude Code)"
  elif ! command -v git >/dev/null 2>&1; then
    echo "   git is not installed; skipping gstack" >&2
  else
    run git clone --single-branch --depth 1 "$GSTACK_REPO" "$GSTACK_DIR"
    if [ "$DRY_RUN" = 1 ]; then
      printf '+ (cd %s && ./setup)\n' "$GSTACK_DIR"
    else
      (cd "$GSTACK_DIR" && ./setup)
    fi
  fi
fi

echo
echo "Done. Start a new Claude Code session to load the skills."
