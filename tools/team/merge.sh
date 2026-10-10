#!/bin/sh
# Supervisor only: fast-forward a reviewed task into master, close its issue, remove the worktree.
# Usage: tools/team/merge.sh <id> [--james-approved]
#   --james-approved is required when the issue needs James's approval; pass it only after James
#   said so in chat.
set -eu
. "$(dirname "$0")/lib.sh"
id=$(norm_id "${1:?usage: merge.sh ID [--james-approved]}")
is_human "$id" && die "#$id is needs-human: James merges it"
[ "$(git -C "$ROOT" symbolic-ref --short HEAD)" = "$MAIN" ] || die "main checkout is not on $MAIN"
[ -z "$(git -C "$ROOT" status --porcelain --untracked-files=no)" ] || die "main checkout has uncommitted changes"
if needs_james "$id" && [ "${2:-}" != --james-approved ]; then
    die "#$id needs James's approval: show him .review/$id/ and the reviewer's summary, then rerun with --james-approved"
fi
"$(dirname "$0")/check.sh" "$id"

lock
git -C "$ROOT" merge -q --ff-only "issue/$id" \
    || die "#$id is not a fast-forward of $MAIN: ask $(claim_field "$id" owner) to rebase issue/$id onto $MAIN"
f=$(issue_file "$id")
sed -i 's/^status: .*/status: done/; /^branch: /d' "$f"
mkdir -p "$ROOT/issues/closed"
git -C "$ROOT" add "$f"
git -C "$ROOT" mv "$f" "$ROOT/issues/closed/"
git -C "$ROOT" commit -q -m "#$id: Done"
git -C "$ROOT" worktree remove --force "$WORKTREES/$id"
git -C "$ROOT" branch -d "issue/$id" >/dev/null
rm -f "$CLAIMS/$id"
echo "merged #$id"
