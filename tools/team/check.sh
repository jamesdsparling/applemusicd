#!/bin/sh
# Verify a task branch is ready for review/merge: committed and clean, rebased on master,
# only owned paths changed, review packet present when James must approve, tools/check.sh passes.
# Usage: tools/team/check.sh <id>
set -eu
. "$(dirname "$0")/lib.sh"
id=$(norm_id "${1:?usage: check.sh ID}")
wt="$WORKTREES/$id"
[ -d "$wt" ] || die "#$id has no worktree"
[ -z "$(git -C "$wt" status --porcelain)" ] || die "#$id: uncommitted changes in $wt; commit or discard them"
git -C "$wt" merge-base --is-ancestor "$MAIN" HEAD || die "#$id: issue/$id is not rebased on $MAIN; run git -C $wt rebase $MAIN"
changed=$(git -C "$wt" diff --name-only "$MAIN...HEAD")
[ -n "$changed" ] || die "#$id: no commits on issue/$id"

bad=""
for p in $changed; do path_owned "$id" "$p" || bad="$bad $p"; done
[ -z "$bad" ] || die "#$id changed files it does not own:$bad (owns: $(issue_field "$id" owns))"

if needs_james "$id"; then
    packet="$ROOT/.review/$id/review.md"
    [ -s "$packet" ] || die "#$id needs James's approval: write the review packet $packet (what changed, why, screenshots/measurements)"
    req=$(awk '/^## Review/ { r = 1; next } /^## / { r = 0 } r && /Changes requested/ { last = $0 } END { print last }' "$(issue_file "$id")")
    if [ -n "$req" ]; then
        words=$(printf '%s' "$req" | sed 's/.*Changes requested[^A-Za-z0-9]*//' | cut -d' ' -f1-6)
        grep -q -F "$words" "$packet" || die "#$id: the packet must address the newest change request; quote it: \"$words\""
    fi
fi

(cd "$wt" && "$ROOT/tools/check.sh") >"$ROOT/.team/check-$id.log" 2>&1 \
    || die "#$id: tools/check.sh failed; see .team/check-$id.log (tail: $(tail -5 "$ROOT/.team/check-$id.log" | tr '\n' ' '))"
echo "#$id: checks passed"
