#!/usr/bin/env bash
set -euo pipefail
src="$(cd "$(dirname "$0")" && pwd)"
tmp=$(mktemp -d)
trap '[ -n "${KEEP:-}" ] || rm -rf "$tmp"' EXIT
fail() { echo "FAIL: $*"; exit 1; }
repo="$tmp/repo"
mkdir -p "$repo/tools" "$tmp/fake"
cp "$src/issue" "$src/dispatch" "$repo/tools/"
export FAKE_CLAUDE="$tmp/fake" AM_CLAUDE="$tmp/claude" AM_CHECK=true AM_NO_NOTIFY=1
cat >"$AM_CLAUDE" <<'FAKE'
#!/usr/bin/env bash
cd_state="$FAKE_CLAUDE"
case "$1" in
agents) cat "$cd_state/agents.json" 2>/dev/null || echo '[]' ;;
stop) echo "$2" >>"$cd_state/stopped"; echo "stopped $2" ;;
--bg)
  if [ -n "${FAKE_FAIL:-}" ] && [[ "$PWD" == *"$FAKE_FAIL" ]]; then echo "Workspace not trusted."; exit 1; fi
  n=$(($(cat "$cd_state/n" 2>/dev/null || echo 0) + 1)); echo $n >"$cd_state/n"
  id=$(printf 'abc%05x' "$n")
  echo "$id $PWD AM_WORKER=${AM_WORKER:-} AM_PLAYBACK=${AM_PLAYBACK:-} $*" >>"$cd_state/launched"
  python3 - "$cd_state/agents.json" "$id" "$PWD" <<'PY'
import json, sys
path, sid, cwd = sys.argv[1:]
try: d = json.load(open(path))
except OSError: d = [{"pid": 1, "kind": "interactive"}]
d.append({"id": sid, "cwd": cwd, "kind": "background", "state": "working"})
json.dump(d, open(path, "w"))
PY
  echo "backgrounded · $id · name" ;;
esac
FAKE
chmod +x "$AM_CLAUDE"
setstate() {
  python3 - "$FAKE_CLAUDE/agents.json" "$1" "$2" <<'PY'
import json, sys
path, sid, state = sys.argv[1:]
d = json.load(open(path))
for s in d:
    if s.get("id") == sid: s["state"] = state
json.dump(d, open(path, "w"))
PY
}
session() { awk -v id="$1" '$2 ~ "issue-" id "$" {s=$1} END {print s}' "$FAKE_CLAUDE/launched"; }
cd "$repo"
git init -q -b master
git config user.name test
git config user.email test@example.com
printf ".claude/worktrees/\n.review/\n" >.gitignore
issue() { python3 -I tools/issue "$@"; }
dispatch() { python3 -I tools/dispatch run --once --no-audit "$@" >>"$tmp/dispatch.log" 2>&1; }
issue new feature "One" --area gtk/album --priority high >/dev/null
issue new change "Two" --area gtk/album --priority high --related 1 >/dev/null
issue new bug "Three" --area daemon/rpc >/dev/null
issue new chore "Four" --area build --priority low >/dev/null
issue new bug "Five" --area daemon/engine >/dev/null
issue new chore "Six" --area build >/dev/null
issue set auto=no 4 >/dev/null
issue set needs=playback 5 >/dev/null
git add -A && git commit -qm init

dispatch --max 2
[ "$(wc -l <"$FAKE_CLAUDE/launched")" = 2 ] || fail "should start two workers"
[ -n "$(session 1)" ] && [ -n "$(session 3)" ] || fail "should start #1 (high) and #3, skipping #2 (related to #1)"
grep -q "issue-1 AM_WORKER=1 AM_PLAYBACK= --bg --permission-mode bypassPermissions" "$FAKE_CLAUDE/launched" || fail "worker launch arguments"
grep -q '^status: in-progress' issues/0001-*.md && grep -q '^status: in-progress' issues/0003-*.md || fail "launch claims"
dispatch --max 2
[ "$(wc -l <"$FAKE_CLAUDE/launched")" = 2 ] || fail "no new workers while two are running"

t3=.claude/worktrees/issue-3
echo fix >"$t3/fix.txt" && git -C "$t3" add fix.txt && git -C "$t3" commit -qm "#3: Fix"
(cd "$t3" && python3 -I tools/issue finish 3 >/dev/null 2>&1) || fail "worker finish"
setstate "$(session 3)" blocked
setstate "$(session 1)" done
dispatch --max 2
grep -q "$(session 3)" "$FAKE_CLAUDE/stopped" && grep -q "$(session 1)" "$FAKE_CLAUDE/stopped" || fail "finished sessions are stopped"
[ ! -d "$t3" ] || fail "merged worktree pruned"
grep -q 'waiting for input' issues/closed/0003-*.md && fail "a finished issue whose session idles is not a question"
grep -q '^status: blocked' issues/0001-*.md || fail "a worker that stopped mid-issue blocks it"
grep -q 'ended (done) without finishing' issues/0001-*.md || fail "the stop is recorded"
[ -n "$(session 6)" ] || fail "#6 should start next"
[ -z "$(session 2)" ] || fail "#2 must wait while related #1 is blocked"
[ -z "$(session 4)" ] && [ -z "$(session 5)" ] || fail "auto:no and needs:playback are skipped"

issue answer 1 "Carry on" >/dev/null
setstate "$(session 6)" done
first=$(session 1)
dispatch --max 1
[ "$(session 1)" != "$first" ] || fail "an answered issue is resumed"
grep -q '^status: in-progress' issues/0001-*.md || fail "resume claims again"

setstate "$(session 1)" done
issue status 1 open >/dev/null && git commit -qam reopen
n=$(wc -l <"$FAKE_CLAUDE/launched")
dispatch --max 1 --cap "$n"
[ "$(wc -l <"$FAKE_CLAUDE/launched")" = "$n" ] || fail "daily cap"
python3 -I tools/dispatch stop >/dev/null
dispatch --max 1
[ "$(wc -l <"$FAKE_CLAUDE/launched")" = "$n" ] || fail "stop file"
rm "$(git rev-parse --git-common-dir)/am-dispatch/STOP"
dispatch --max 3 --allow-playback
[ -n "$(session 5)" ] || fail "--allow-playback starts needs:playback issues"
grep -q "issue-5 AM_WORKER=1 AM_PLAYBACK=1 " "$FAKE_CLAUDE/launched" && ! grep -q "issue-[^5] .*AM_PLAYBACK=1" "$FAKE_CLAUDE/launched" || fail "only needs:playback workers get AM_PLAYBACK"
python3 -I tools/dispatch status >/dev/null || fail "status"
issue new chore "Seven" --area docs --priority highest >/dev/null
issue new chore "Eight" --area docs --priority highest --related 7 >/dev/null
git add -A && git commit -qm more
n=$(wc -l <"$FAKE_CLAUDE/launched")
FAKE_FAIL=issue-7 dispatch --max 5 --allow-playback
grep -q '^status: blocked' issues/0007-*.md || fail "a failed launch blocks the issue"
grep -q 'could not start a worker: Workspace not trusted' issues/0007-*.md || fail "a failed launch is recorded"
[ -z "$(session 8)" ] || fail "an issue related to one attempted in the same pass waits"
issue new chore "Only" --area misc --priority low >/dev/null
issue new chore "Not this" --area misc --priority highest >/dev/null
git add -A && git commit -qm only
o=$(ls issues/*-only.md | sed 's|issues/0*||; s|-.*||')
dispatch --max 5 --only "$o"
[ -n "$(session "$o")" ] || fail "--only starts the named issue"
[ -z "$(session "$((o + 1))")" ] || fail "--only leaves other issues alone"
for t in "Lab x:lab/x" "Lab y:lab/y" "Other z:other/z" "Lab x2:lab/x"; do issue new feature "${t%%:*}" --area "${t#*:}" --priority highest >/dev/null; done
git add -A && git commit -qm overlap
x=$(ls issues/*-lab-x.md | sed 's|issues/0*||; s|-.*||')
dispatch --max 5 --cap 99 --only "$x" "$((x + 1))" "$((x + 2))"
[ -n "$(session "$x")" ] && [ -n "$(session "$((x + 2))")" ] || fail "issues in different components run together"
[ -z "$(session "$((x + 1))")" ] || fail "two workers never share a component"
setstate "$(session "$x")" done
dispatch --max 5 --cap 99 --only "$((x + 1))" "$((x + 3))"
[ -n "$(session "$((x + 1))")" ] || fail "the component is free once its worker stops"
[ -z "$(session "$((x + 3))")" ] || fail "an issue waits while another in its area is held"
audit() { python3 -I tools/dispatch run --once --max 0 --cap 99 "$@" >>"$tmp/dispatch.log" 2>&1; }
launches() { grep -c "worktrees/audit " "$FAKE_CLAUDE/launched" || true; }
audit
at=.claude/worktrees/audit
[ "$(launches)" = 1 ] || fail "the first pass starts a full audit"
grep "worktrees/audit " "$FAKE_CLAUDE/launched" | grep -q "whole codebase" || fail "the first audit covers everything"
[ -d "$at" ] && [ -z "$(git -C "$at" branch --show-current)" ] || fail "the audit runs in a detached worktree"
printf 'Leak in rpc.js:3\n\n## Repro / measurement\n\n- grows 1 MB a minute\n' >"$tmp/finding.md"
(cd "$at" && python3 -I tools/issue new bug "Leak" --area daemon/rpc --priority low --body "$tmp/finding.md" >/dev/null)
f=$(ls issues/*-leak.md)
grep -q 'Leak in rpc.js:3' "$f" && grep -q 'grows 1 MB' "$f" && grep -q '^## Notes / attempts' "$f" || fail "an audit files issues with a body on master"
audit
[ "$(launches)" = 1 ] || fail "one audit at a time"
grep "worktrees/audit " "$FAKE_CLAUDE/launched" | grep -q "$repo/.review/audit/" || fail "the prompt names the report in the main checkout"
mkdir -p "$at/.review/audit" && echo report >"$at/.review/audit/r.md"
setstate "$(grep "worktrees/audit " "$FAKE_CLAUDE/launched" | tail -1 | cut -d' ' -f1)" done
audit
[ -f .review/audit/r.md ] || fail "a report written in the worktree is copied to the main checkout"
audit
[ -d "$at" ] || fail "a finished audit's worktree stays so the session can be reopened"
python3 -c 'import json,sys; assert json.load(open(sys.argv[1]))["last"]' "$(git rev-parse --git-common-dir)/am-dispatch/audit.json" || fail "the audited commit is recorded"
audit
[ "$(launches)" = 1 ] || fail "no audit until enough has changed"
python3 -I tools/dispatch audit >/dev/null
audit
[ "$(launches)" = 2 ] || fail "tools/dispatch audit asks for one"
grep "worktrees/audit " "$FAKE_CLAUDE/launched" | tail -1 | grep -q "changes since the last audit" || fail "later audits cover the diff"
issue check || fail "check"
echo DISPATCH-TEST-OK
