#!/usr/bin/env bash
set -euo pipefail
id=${1:?usage: try.sh <issue>   (FAKE=1 for the fake daemon, SIZE="w h", FLOAT=0 to tile)}
main=$(cd "$(git -C "$(dirname "$0")" rev-parse --path-format=absolute --git-common-dir)/.." && pwd)
tree=$main/.claude/worktrees/issue-$id
[ -d "$tree" ] || { echo "no worktree for #$id ($tree)" >&2; exit 1; }
echo "#$id on $(git -C "$tree" branch --show-current), $(git -C "$tree" log --oneline master..HEAD | wc -l) commits beyond master"
if [ -z "${FAKE:-}" ] && [ -n "$(git -C "$tree" diff --name-only master...HEAD -- daemon crates/proto)" ]; then
  echo "the branch changes the daemon, which your running daemon doesn't have: using the branch's fake daemon"
  echo "for real data: tools/dev-daemon.sh $id && FAKE=0 tools/try.sh $id, then tools/dev-daemon.sh to go back to master"
  FAKE=1
fi
cd "$tree"
AM_HEADLESS=0 FAKE=${FAKE:-0} exec tools/sway/run-gui.sh
