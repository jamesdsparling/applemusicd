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
printf ".claude/worktrees/\n.review/\n" >.gitignore
issue() { python3 -I tools/issue "$@"; }
git add -A && git commit -qm base
issue new feature "Lists" --area gtk/lists >/dev/null
issue new bug "Daemon" --area daemon/rpc --related 1 >/dev/null
true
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
git log -1 --format=%s | grep -q '^#3: File Found while working$' || fail "new from a worktree did not commit"
issue new chore "Desk" --area build >/dev/null
[ -f issues/0004-desk.md ] || fail "ids must stay unique"
[ -z "$(git status --porcelain)" ] || fail "desk new left the main checkout dirty"
git log -1 --format=%s | grep -q '^#4: File Desk$' || fail "desk new did not commit"
issue priority high 4 >/dev/null
git log -1 --format=%s | grep -q '^#4: Priority high$' || fail "desk priority did not commit"
issue relate 1 4 >/dev/null
git log -1 --format=%s | grep -q '^#1: Relate to #4$' || fail "desk relate did not commit"
echo unrelated >other.txt; git add other.txt
issue priority low 4 >/dev/null
[ "$(git diff --cached --name-only)" = other.txt ] || fail "desk commit swept in staged unrelated files"
git commit -qm other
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
[ -z "$(git status --porcelain)" ] || fail "set left the main checkout dirty"

wt status 2 done abc123 >/dev/null
f=issues/closed/0002-daemon.md
[ -f "$f" ] || fail "done should move to closed/"
awk '/^## Resolution/{r=1} /^## Questions/{r=0} r' "$f" | grep -q -- '- abc123' || fail "commits go under Resolution"
[ -z "$(git status --porcelain)" ] || fail "worker status left the main checkout dirty"
for i in 1 2 3 4 5 6; do wt new chore "Parallel $i" --area build >/dev/null & done
wait
[ "$(ls issues/*-parallel-*.md | sed 's|issues/0*||; s|-.*||' | sort -u | wc -l)" = 6 ] || fail "parallel new gave duplicate ids"
[ "$(git log --format=%s | grep -c '^#.*: File Parallel')" = 6 ] || fail "parallel new commits"
export AM_CHECK=true
newid() { issue new "$@" | sed 's|.*/0*||; s|-.*||'; }
g=$(newid feature "Gui" --area gtk/album)
d=$(newid bug "Fix" --area daemon/rpc)
e=$(newid bug "Escalate" --area gtk/lists)
[ -z "$(git status --porcelain)" ] || fail "new left the main checkout dirty"
at() { local t=$1; shift; (cd "$t" && python3 -I tools/issue "$@"); }

td=$(issue claim "$d")
echo fix >"$td/fix.txt" && git -C "$td" add fix.txt && git -C "$td" commit -qm "#$d: Fix"
echo desk >desk.txt && git add desk.txt && git commit -qm desk
AM_CHECK=false at "$td" finish "$d" >/dev/null 2>&1 && fail "finish must stop when the check fails"
grep -q '^status: in-progress' issues/*-fix.md || fail "a failed check must not change the status"
at "$td" finish "$d" >/dev/null 2>&1 || fail "finish of an auto issue"
[ -f fix.txt ] || fail "finish did not merge into the main checkout"
[ -z "$(git log --merges --format=%h)" ] || fail "history should stay linear"
fixed=$(git log --format='%h %s' | awk -v s="#$d: Fix" '$0 ~ s {print $1}')
grep -q -- "- $fixed" issues/closed/*-fix.md || fail "done should list the rebased commit"
[ -z "$(git status --porcelain)" ] || fail "finish left the main checkout dirty"

tg=$(issue claim "$g")
echo gui >"$tg/gui.txt" && git -C "$tg" add gui.txt && GIT_AUTHOR_DATE=@1700000000 git -C "$tg" commit -qm "#$g: Gui"
{ at "$tg" finish "$g" 2>&1 || true; } | grep -q "needs James's approval" || fail "gtk feature finish should ask for a review packet"
mkdir -p ".review/$g" && echo summary >".review/$g/review.md"
at "$tg" finish "$g" >/dev/null 2>&1 || fail "finish with a review packet"
grep -q '^status: review' issues/*-gui.md || fail "finish should wait for review"
[ ! -f gui.txt ] || fail "an issue waiting for review must not merge"
issue reject "$g" "Bigger art" >/dev/null
grep -q '^status: open' issues/*-gui.md || fail "reject reopens"
grep -q -- '- Changes requested: Bigger art' issues/*-gui.md || fail "reject records feedback"
[ "$(issue claim "$g")" = "$tg" ] || fail "claim resumes the existing worktree"
at "$tg" show "$g" >/dev/null
git -C "$tg" rebase -q master
grep -q 'Bigger art' "$tg"/issues/*-gui.md || fail "the worker sees the feedback after rebasing"
{ at "$tg" finish "$g" 2>&1 || true; } | grep -q "changes requested after the last commit" || fail "finish must refuse unaddressed feedback"
grep -q "^status: in-progress" issues/*-gui.md || fail "a refused finish leaves the status alone"
echo bigger >"$tg/gui.txt" && git -C "$tg" commit -qam "#$g: Bigger art"
{ at "$tg" finish "$g" 2>&1 || true; } | grep -q "must quote the newest" || fail "finish must refuse a packet that ignores the newest request"
echo "Addressed: Bigger art -> done" >>".review/$g/review.md"
at "$tg" finish "$g" >/dev/null 2>&1 || fail "finish after changes"
echo blocker >gui.txt
issue approve "$g" >/dev/null 2>&1 && fail "approve must not overwrite files in the main checkout"
grep -q '^status: merging' issues/*-gui.md || fail "a blocked merge leaves merging"
rm gui.txt
issue approve "$g" >/dev/null 2>&1 || fail "approve after the blocker is gone"
[ -f gui.txt ] && [ -f issues/closed/*-gui.md ] || fail "approve merges and closes"

te=$(issue claim "$e")
mkdir -p "$te/crates/gtk/ui" && echo x >"$te/crates/gtk/ui/a.blp" && git -C "$te" add -A && git -C "$te" commit -qm "#$e: Layout"
{ at "$te" finish "$e" 2>&1 || true; } | grep -q "needs James's approval" || fail "a diff touching ui/ needs approval"
[ ! -f crates/gtk/ui/a.blp ] || fail "an escalated issue must not merge"
issue set approval=auto "$e" >/dev/null || fail "desk waives approval"
grep -q '^approval: waived' issues/*-"$e"*.md 2>/dev/null || grep -rq '^approval: waived' issues/ || fail "desk auto is recorded as waived"
at "$te" finish "$e" >/dev/null 2>&1 || fail "a waived approval merges despite ui/ changes"
[ -f crates/gtk/ui/a.blp ] || fail "a waived issue merges"

(cd "$td" && exec setsid sleep 300) &
sleep 0.3
issue prune >/dev/null 2>&1
[ ! -d "$td" ] && [ ! -d "$tg" ] || fail "prune removes merged worktrees"
[ -z "$(git branch --list "issue/$d" "issue/$g")" ] || fail "prune deletes merged branches"
[ -z "$(ls -l /proc/*/cwd 2>/dev/null | grep -F "$td")" ] || fail "prune stops processes left in a merged worktree"
[ -d "$tree" ] || fail "prune keeps open and unmerged worktrees"
issue check || fail "check"
echo ISSUE-TEST-OK
