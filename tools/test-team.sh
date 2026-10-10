#!/usr/bin/env bash
set -euo pipefail
unset TEAM_CWD
root=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL: $*"; exit 1; }
repo="$tmp/repo"
mkdir -p "$repo/issues/closed" "$repo/tools" "$repo/.claude" "$repo/a" "$repo/crates/gtk/ui"
cp -r "$root/tools/team" "$repo/tools/team"
cp -r "$root/.claude/hooks" "$repo/.claude/hooks"
printf '#!/bin/sh\necho CHECK-OK\n' >"$repo/tools/check.sh"
printf '#!/bin/sh\nexit 0\n' >"$repo/tools/worktree-setup.sh"
chmod +x "$repo/tools/check.sh" "$repo/tools/worktree-setup.sh"
printf '/.worktrees/\n/.team/\n.review/\n' >"$repo/.gitignore"
issue() {
  local id=$1; shift
  { echo "---"; echo "id: $id"; echo "title: Issue $id"; echo "status: open"; echo "priority: normal"
    for kv in "$@"; do echo "$kv"; done; echo "---"; echo "## Report"; echo; echo "## Review"; } \
    >"$repo/issues/$(printf %04d "$id")-issue-$id.md"
}
issue 1 "owns: a/" "depends: none" "approval: auto"
issue 2 "owns: a/x.rs" "depends: none"
issue 3 "owns: b/" "needs-human: yes"
issue 4 "owns: c/" "depends: 1"
issue 5 "owns: p/" "resources: playback" "approval: auto"
issue 6 "owns: q/" "resources: playback"
issue 7 "owns: crates/gtk/" "depends: none"
issue 9 "owns: d/" "depends: none"
echo x >"$repo/a/keep"
cd "$repo"
git init -q -b master
git config user.name t && git config user.email t@e
git add -A && git commit -qm init
git branch issue/9 && git -c advice.detachedHead=false checkout -q issue/9 && mkdir d && echo 1 >d/f && git add d && git commit -qm "#9: Work" && git checkout -q master
nine=$(git rev-parse issue/9)

t=tools/team
ok() { "$@" >/dev/null 2>&1 || fail "should succeed: $*"; }
no() { local want=$1; shift; local out; if out=$("$@" 2>&1); then fail "should fail: $*"; fi; grep -q -- "$want" <<<"$out" || fail "$* failed without '$want': $out"; }

ok $t/claim.sh 1 dev-1
[ -d .worktrees/1 ] && [ "$(git -C .worktrees/1 branch --show-current)" = issue/1 ] || fail "claim made no worktree"
grep -q '^state=in-progress' .team/claims/1 || fail "claim state"
no "already claimed" $t/claim.sh 1 dev-2
no "overlaps" $t/claim.sh 2 dev-2
no "needs-human" $t/claim.sh 3 dev-2
no "depends on #1" $t/claim.sh 4 dev-2
ok $t/claim.sh 5 dev-5
no "conflict" $t/claim.sh 6 dev-6
ok $t/claim.sh 9 dev-9
[ "$(git -C .worktrees/9 rev-parse HEAD)" = "$nine" ] || fail "claim did not reuse issue/9"

no "no commits" $t/check.sh 1
echo 2 >.worktrees/1/a/x.rs
no "uncommitted" $t/check.sh 1
git -C .worktrees/1 add -A && git -C .worktrees/1 commit -qm "#1: x"
ok $t/check.sh 1
mkdir -p .worktrees/1/e && echo 3 >.worktrees/1/e/y && git -C .worktrees/1 add -A && git -C .worktrees/1 commit -qm "#1: e"
no "does not own" $t/check.sh 1
git -C .worktrees/1 reset -q --hard HEAD~1
echo m >m && git add m && git commit -qm "master moves"
no "not rebased" $t/check.sh 1
git -C .worktrees/1 rebase -q master
ok $t/check.sh 1

ok $t/claim.sh 7 dev-7
mkdir -p .worktrees/7/crates/gtk/ui && echo ui >.worktrees/7/crates/gtk/ui/w.blp && git -C .worktrees/7 add -A && git -C .worktrees/7 commit -qm "#7: ui"
no "review packet" $t/check.sh 7
mkdir -p .review/7 && echo "Summary" >.review/7/review.md
ok $t/check.sh 7
echo "Changes requested: make the bar blue please" >>issues/0007-issue-7.md && git commit -qam "#7: Changes requested"
git -C .worktrees/7 rebase -q master
no "make the bar blue please" $t/check.sh 7
echo "- make the bar blue please: done" >>.review/7/review.md
ok $t/check.sh 7
no "james-approved" $t/merge.sh 7
ok $t/merge.sh 7 --james-approved

no "not rebased" $t/merge.sh 1
git -C .worktrees/1 rebase -q master
ok $t/merge.sh 1
[ -e issues/closed/0001-issue-1.md ] && [ ! -e issues/0001-issue-1.md ] || fail "merge did not move the issue to closed/"
grep -q '^status: done' issues/closed/0001-issue-1.md || fail "merge did not set status: done"
[ ! -d .worktrees/1 ] && [ ! -e .team/claims/1 ] || fail "merge left the worktree or claim"
! git rev-parse -q --verify refs/heads/issue/1 >/dev/null || fail "merge left the branch"
[ -z "$(git rev-list --merges master)" ] || fail "merge made a merge commit"
[ "$(git log -1 --format=%s)" = "#1: Done" ] || fail "merge commit subject"
ok $t/claim.sh 4 dev-4

no "unmerged commits" $t/release.sh 9
ok $t/release.sh 9 --keep-branch
[ ! -e .team/claims/9 ] && git rev-parse -q --verify refs/heads/issue/9 >/dev/null || fail "release --keep-branch"

ok $t/state.sh 5 blocked
grep -q '^state=blocked' .team/claims/5 || fail "state.sh"
no "unknown state" $t/state.sh 5 sleeping
board=$($t/status.sh)
grep -qE '^5 +blocked +dev-5 ' <<<"$board" || fail "status shows the claim: $board"
grep -qE '^3 +needs-human ' <<<"$board" || fail "status shows needs-human: $board"
grep -qE '^6 +open +- +yes ' <<<"$board" || fail "status shows open issues: $board"
! grep -qE '^1 ' <<<"$board" || fail "status hides closed issues"

ok $t/lint.sh
issue 10 "depends: none"
no "no owns" $t/lint.sh
cp issues/0010-issue-10.md issues/0011-issue-10.md
no "duplicate id 10" $t/lint.sh
no "does not match" $t/lint.sh
rm issues/0010-issue-10.md issues/0011-issue-10.md

hook() { local h=$1 json=$2; CLAUDE_PROJECT_DIR=$repo .claude/hooks/$h <<<"$json" >/dev/null 2>&1; }
hook task-created.sh '{"task_subject":"hello"}' && fail "task-created accepts a subject without an id"
hook task-created.sh '{"task_subject":"#3: x"}' && fail "task-created accepts needs-human"
hook task-created.sh '{"task_subject":"#1: x"}' && fail "task-created accepts a closed issue"
hook task-created.sh '{"task_subject":"#6: x"}' || fail "task-created rejects an open issue"
hook task-created.sh '{"task_subject":"#6 review: x"}' || fail "task-created rejects a review"
hook task-created.sh '{"task_subject":"Audit: today"}' || fail "task-created rejects an audit"
edit() { hook guard-edits.sh "{\"tool_name\":\"Write\",\"tool_input\":{\"file_path\":\"$1\"}}"; }
edit "$repo/.worktrees/5/a/x.rs" && fail "guard-edits allows a path outside owns"
edit "$repo/.worktrees/5/p/x.rs" || fail "guard-edits blocks an owned path"
edit "$repo/.worktrees/6/q/x.rs" && fail "guard-edits allows an unclaimed worktree"
edit "$repo/src/main.rs" && fail "guard-edits allows the main checkout while tasks are in flight"
edit "$repo/issues/0012-new.md" || fail "guard-edits blocks issues/"
edit "$tmp/scratch.txt" || fail "guard-edits blocks scratch files"
mkdir -p .worktrees/5/p && echo dirty >.worktrees/5/p/x
hook teammate-idle.sh '{"teammate_name":"dev-5"}' && fail "teammate-idle allows uncommitted work"
hook teammate-idle.sh '{"teammate_name":"dev-4"}' || fail "teammate-idle blocks a clean teammate"
hook task-completed.sh '{"task_subject":"#5: x"}' && fail "task-completed accepts a dirty task"
rm .worktrees/5/p/x
hook task-completed.sh '{"task_subject":"#5 review: x"}' || fail "task-completed blocks a review"
echo TEAM-TEST-OK
