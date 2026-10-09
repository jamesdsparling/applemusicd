#!/usr/bin/env bash
set -euo pipefail
src="$(cd "$(dirname "$0")" && pwd)/issue"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL: $*"; exit 1; }
repo="$tmp/repo"
mkdir -p "$repo/tools"
cp "$src" "$repo/tools/issue"
cd "$repo"
git init -q -b master
git config user.name test
git config user.email test@example.com
echo .claude/worktrees/ >.gitignore
issue() { python3 -I tools/issue "$@"; }
issue new feature "Lists" --area gtk/lists >/dev/null
issue new bug "Daemon" --area daemon/rpc --related 1 >/dev/null
git add -A && git commit -qm init
grep -q '^approval: required' issues/0001-*.md || fail "gtk feature should need approval"
grep -q '^approval: auto' issues/0002-*.md || fail "daemon bug should not need approval"

tree=$(issue claim 2)
[ -d "$tree" ] || fail "claim did not create the worktree"
[ "$(git -C "$tree" branch --show-current)" = issue/2 ] || fail "worktree is not on issue/2"
grep -q '^status: in-progress' issues/0002-*.md || fail "claim not on master"
grep -q '^branch: issue/2' issues/0002-*.md || fail "claim did not record the branch"
[ -z "$(git status --porcelain)" ] || fail "claim left the main checkout dirty"
git log -1 --format=%s | grep -q '^#2: Claim$' || fail "claim commit message"
issue claim 2 >/dev/null 2>&1 && fail "claiming an in-progress issue twice should fail"

wt() { (cd "$tree" && python3 -I tools/issue "$@"); }
wt new chore "Found while working" --area build --related 2 >/dev/null
[ -f issues/0003-found-while-working.md ] || fail "new from a worktree should write to the main checkout"
[ ! -f "$tree/issues/0003-found-while-working.md" ] || fail "new from a worktree wrote to the worktree"
grep -q '^related: 1, 3' issues/0002-*.md || fail "relate from a worktree"
git log -1 --format=%s | grep -q '^File #3: Found while working$' || fail "new from a worktree did not commit"
issue new chore "Desk" --area build >/dev/null
[ -f issues/0004-desk.md ] || fail "ids must stay unique"
[ -n "$(git status --porcelain issues/0004-desk.md)" ] || fail "desk writes stay uncommitted"
git add -A && git commit -qm "File #4"
wt ls | grep -q 'in-progress' || fail "ls in a worktree should show master's state"

printf 'x\n' >>issues/0001-lists.md
wt priority high 1 >/dev/null 2>&1 && fail "worker writes must refuse a dirty main file"
git checkout -q issues/0001-lists.md

sed -i 's/^## Notes \/ attempts$/&\n\n- tried something/' "$tree"/issues/0002-*.md
git -C "$tree" commit -qam "#2: Notes"
wt ask 2 "Which one?" >/dev/null
grep -q '^status: blocked' issues/0002-*.md || fail "ask should block"
wt show 2 | grep -q 'tried something' || fail "show of the worker's own issue reads the branch"
issue show 2 | grep -q 'Q: Which one' || fail "show on the desk reads master"
issue answer 2 "The second" >/dev/null
grep -q '^status: open' issues/0002-*.md || fail "answer should reopen"
git -C "$tree" rebase -q master || fail "branch notes and master questions should rebase cleanly"
grep -q 'tried something' "$tree"/issues/0002-*.md || fail "rebase lost notes"
grep -q 'A: The second' "$tree"/issues/0002-*.md || fail "rebase lost the answer"

wt set approval=auto 1 >/dev/null 2>&1 && fail "workers cannot drop approval"
issue set approval=auto 1 >/dev/null || fail "the desk can drop approval"
issue set needs=playback 2 >/dev/null
grep -q '^needs: playback' issues/0002-*.md || fail "set needs"
git add -A && git commit -qm set

wt status 2 done abc123 >/dev/null
f=issues/closed/0002-daemon.md
[ -f "$f" ] || fail "done should move to closed/"
awk '/^## Resolution/{r=1} /^## Questions/{r=0} r' "$f" | grep -q -- '- abc123' || fail "commits go under Resolution"
[ -z "$(git status --porcelain)" ] || fail "worker status left the main checkout dirty"
for i in 1 2 3 4 5 6; do wt new chore "Parallel $i" --area build >/dev/null & done
wait
[ "$(ls issues/*-parallel-*.md | sed 's|issues/0*||; s|-.*||' | sort -u | wc -l)" = 6 ] || fail "parallel new gave duplicate ids"
[ "$(git log --format=%s | grep -c '^File #.*: Parallel')" = 6 ] || fail "parallel new commits"
issue check || fail "check"
echo ISSUE-TEST-OK
