#!/bin/sh
# Abandon a claim: removes the worktree and branch (discarding unmerged work).
# Usage: tools/team/release.sh <id> [--force] [--keep-branch]
#   --keep-branch keeps issue/<id> (and its commits) for a later claim; only the worktree goes.
set -eu
. "$(dirname "$0")/lib.sh"
id=$(norm_id "${1:?usage: release.sh ID [--force] [--keep-branch]}")
force=no; keep=no
for a in "$@"; do case "$a" in --force) force=yes ;; --keep-branch) keep=yes ;; esac; done
lock
[ -e "$CLAIMS/$id" ] || die "#$id is not claimed"
wt=$(claim_field "$id" worktree)
if [ -d "$wt" ] && [ -n "$(git -C "$wt" status --porcelain)" ] && [ $force = no ]; then
    die "#$id has uncommitted changes in $wt; pass --force to discard them"
fi
if [ $keep = no ] && [ $force = no ] && [ -n "$(git -C "$ROOT" log --oneline "$MAIN..issue/$id" 2>/dev/null)" ]; then
    die "#$id has unmerged commits; pass --keep-branch to keep them or --force to discard them"
fi
[ -d "$wt" ] && git -C "$ROOT" worktree remove --force "$wt"
[ $keep = yes ] || git -C "$ROOT" branch -D "issue/$id" >/dev/null 2>&1 || true
rm -f "$CLAIMS/$id"
echo "released #$id"
