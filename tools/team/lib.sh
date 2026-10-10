# Shared helpers for the team workflow. Source, don't execute.
# State:
#   issues/NNNN-*.md, issues/closed/NNNN-*.md  frontmatter: status/depends/owns/resources/approval/needs-human
#                                              (tracked; status changes to done/wontfix only via merge.sh)
#   .team/claims/<id>      local claim record (gitignored): owner, branch, worktree, state
#   .worktrees/<id>/       task worktree on branch issue/<id> (gitignored)

ROOT=$(cd "$(git -C "${TEAM_CWD:-.}" rev-parse --path-format=absolute --git-common-dir)/.." && pwd)
CLAIMS="$ROOT/.team/claims"
WORKTREES="$ROOT/.worktrees"
MAIN=master
mkdir -p "$CLAIMS"

die() { echo "$*" >&2; exit 1; }

# norm_id "#058" -> 58
norm_id() { printf '%s' "$1" | sed 's/^#//; s/^0*//'; }

issue_file() {
    n=$(printf '%04d' "$(norm_id "$1")")
    f=$(ls "$ROOT"/issues/"$n"-*.md "$ROOT"/issues/closed/"$n"-*.md 2>/dev/null | head -1)
    [ -n "$f" ] || return 1
    echo "$f"
}

# issue_field ID field  -> value from the issue's frontmatter on master (e.g. owns, depends, status)
issue_field() {
    awk 'NR == 1 && /^---$/ { f = 1; next } f && /^---$/ { exit } f' "$(issue_file "$1")" |
        sed -n "s/^$2: *//p" | head -1
}

issue_title() { issue_field "$1" title; }

is_human() { [ "$(issue_field "$1" needs-human)" = yes ]; }

is_closed() { case "$(issue_field "$1" status)" in done|wontfix) return 0 ;; esac; return 1; }

claim_field() { sed -n "s/^$2=//p" "$CLAIMS/$1" 2>/dev/null | head -1; }

active_claims() { ls "$CLAIMS" 2>/dev/null; }

lock() {
    i=0
    until mkdir "$ROOT/.team/lock" 2>/dev/null; do
        i=$((i + 1)); [ $i -lt 300 ] || die "could not take .team/lock (stale? remove it)"
        sleep 0.1
    done
    trap 'rmdir "$ROOT/.team/lock" 2>/dev/null' EXIT
}

# Literal prefix of a glob (text before the first wildcard).
glob_prefix() { printf '%s' "${1%%[*?[]*}"; }

# globs_overlap "a b" "c d": conservative test whether two owns lists can touch the same path.
globs_overlap() {
    set -f
    for a in $1; do for b in $2; do
        pa=$(glob_prefix "$a"); pb=$(glob_prefix "$b")
        case "$pa" in "$pb"*) set +f; return 0 ;; esac
        case "$pb" in "$pa"*) set +f; return 0 ;; esac
    done; done
    set +f
    return 1
}

# Exclusive resources: playback (real audio through the lab daemon), rea:exclusive.
resources_conflict() {
    case " $1 " in *" playback "*) case " $2 " in *" playback "*) return 0 ;; esac ;; esac
    case "$1|$2" in
        *rea:exclusive*rea*|*rea*rea:exclusive*) return 0 ;;
    esac
    return 1
}

# path_owned ID relpath: does relpath match the task's owns globs? A trailing / owns the directory.
path_owned() {
    owns=$(issue_field "$1" owns)
    set -f
    for g in $owns; do
        case "$g" in */) g="$g*" ;; esac
        # shellcheck disable=SC2254
        case "$2" in $g) set +f; return 0 ;; esac
    done
    set +f
    return 1
}

# needs_james ID: merging needs James's explicit OK (approval: required, or unset and the branch
# touches the GTK UI or CSS).
needs_james() {
    case "$(issue_field "$1" approval)" in
        required) return 0 ;;
        auto|waived) return 1 ;;
    esac
    git -C "$ROOT" diff --name-only "$MAIN...issue/$1" | grep -q -E '^crates/gtk/ui/|\.css$'
}
