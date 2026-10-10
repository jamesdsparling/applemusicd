#!/usr/bin/env bash
set -euo pipefail
src="$(cd "$(dirname "$0")" && pwd)"
tmp=$(mktemp -d)
trap '[ -n "${KEEP:-}" ] || rm -rf "$tmp"' EXIT
fail() { echo "FAIL: $*"; exit 1; }
unset AM_WORKER AM_PLAYBACK AM_SUPERVISOR
repo="$tmp/repo"
mkdir -p "$repo/tools/workers" "$tmp/fake"
cp "$src/issue" "$src/dispatch" "$src/actions" "$repo/tools/"
cp "$src/workers/worker.md" "$src/workers/usage" "$repo/tools/workers/"
export FAKE_CLAUDE="$tmp/fake" AM_CLAUDE="$tmp/claude" AM_CHECK=true AM_NO_NOTIFY=1
cat >"$AM_CLAUDE" <<'FAKE'
#!/usr/bin/env bash
cd_state="$FAKE_CLAUDE"
case "$1" in
agents) cat "$cd_state/agents.json" 2>/dev/null || echo '[]' ;;
stop) echo "$2" >>"$cd_state/stopped"; echo "stopped $2" ;;
--bg)
  if [ -n "${FAKE_FAIL:-}" ] && [[ "$PWD" == *"$FAKE_FAIL" ]]; then echo "Workspace not trusted."; exit 1; fi
  resume=""; prev=""
  for a in "$@"; do [ "$prev" = --resume ] && resume=$a; prev=$a; done
  if [ -n "$resume" ]; then id=$resume; else
    n=$(($(cat "$cd_state/n" 2>/dev/null || echo 0) + 1)); echo $n >"$cd_state/n"
    id=$(printf 'abc%05x' "$n")
  fi
  echo "$id $PWD AM_WORKER=${AM_WORKER:-} AM_PLAYBACK=${AM_PLAYBACK:-} $(echo "$*" | tr '\n' ' ')" >>"$cd_state/launched"
  python3 - "$cd_state/agents.json" "$id" "$PWD" <<'PY'
import json, sys
path, sid, cwd = sys.argv[1:]
try: d = json.load(open(path))
except OSError: d = [{"pid": 1, "kind": "interactive"}]
d = [s for s in d if s.get("id") != sid]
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
dispatch() { python3 -I tools/dispatch run --once --no-audit --no-supervisor "$@" >>"$tmp/dispatch.log" 2>&1; }
git add -A && git commit -qm base
issue new feature "One" --area gtk/album --priority high >/dev/null
issue new change "Two" --area gtk/album --priority high --related 1 >/dev/null
issue new bug "Three" --area daemon/rpc >/dev/null
issue new chore "Four" --area build --priority low >/dev/null
issue new bug "Five" --area daemon/engine >/dev/null
issue new chore "Six" --area build >/dev/null
issue set auto=no 4 >/dev/null
issue set needs=playback 5 >/dev/null
git add -A; git commit -qm init >/dev/null || true

dispatch --max 2
[ "$(wc -l <"$FAKE_CLAUDE/launched")" = 2 ] || fail "should start two workers"
[ -n "$(session 1)" ] && [ -n "$(session 3)" ] || fail "should start #1 (high) and #3, skipping #2 (related to #1)"
grep -q "issue-1 AM_WORKER= AM_PLAYBACK= --bg --permission-mode bypassPermissions" "$FAKE_CLAUDE/launched" || fail "worker launch arguments, no environment"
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
git merge-base --is-ancestor master issue/1 || fail "a resumed branch is rebased on master before its worker starts"

setstate "$(session 1)" done
issue status 1 open >/dev/null
n=$(wc -l <"$FAKE_CLAUDE/launched")
dispatch --max 1 --cap "$n"
[ "$(wc -l <"$FAKE_CLAUDE/launched")" = "$n" ] || fail "daily cap"
python3 -I tools/dispatch stop >/dev/null
dispatch --max 1
[ "$(wc -l <"$FAKE_CLAUDE/launched")" = "$n" ] || fail "stop file"
rm "$(git rev-parse --git-common-dir)/am-dispatch/STOP"
dispatch --max 3 --allow-playback
[ -n "$(session 5)" ] || fail "--allow-playback starts needs:playback issues"
python3 -c 'import json,sys; w=json.load(open(sys.argv[1])); assert w["5"]["playback"] is True and not any(v["playback"] for k, v in w.items() if k != "5")' "$(git rev-parse --git-common-dir)/am-dispatch/workers.json" || fail "only needs:playback workers are granted playback"
grep "issue-5 " "$FAKE_CLAUDE/launched" | grep -q "Real playback is granted" && ! grep "issue-[^5] " "$FAKE_CLAUDE/launched" | grep -q "Real playback is granted" || fail "the grant is in the prompt"
python3 -I tools/dispatch status >/dev/null || fail "status"
issue new chore "Seven" --area docs --priority highest >/dev/null
issue new chore "Eight" --area docs --priority highest --related 7 >/dev/null
git add -A; git commit -qm x >/dev/null || true
n=$(wc -l <"$FAKE_CLAUDE/launched")
FAKE_FAIL=issue-7 dispatch --max 5 --allow-playback
grep -q '^status: blocked' issues/0007-*.md || fail "a failed launch blocks the issue"
grep -q 'could not start a worker: Workspace not trusted' issues/0007-*.md || fail "a failed launch is recorded"
[ -z "$(session 8)" ] || fail "an issue related to one attempted in the same pass waits"
issue new chore "Only" --area misc --priority low >/dev/null
issue new chore "Not this" --area misc --priority highest >/dev/null
git add -A; git commit -qm x >/dev/null || true
o=$(ls issues/*-only.md | sed 's|issues/0*||; s|-.*||')
dispatch --max 5 --only "$o"
[ -n "$(session "$o")" ] || fail "--only starts the named issue"
[ -z "$(session "$((o + 1))")" ] || fail "--only leaves other issues alone"
for t in "Lab x:lab/x" "Lab y:lab/y" "Other z:other/z" "Lab x2:lab/x"; do issue new feature "${t%%:*}" --area "${t#*:}" --priority highest >/dev/null; done
git add -A; git commit -qm x >/dev/null || true
x=$(ls issues/*-lab-x.md | sed 's|issues/0*||; s|-.*||')
dispatch --max 5 --cap 99 --only "$x" "$((x + 1))" "$((x + 2))"
[ -n "$(session "$x")" ] && [ -n "$(session "$((x + 2))")" ] || fail "issues in different components run together"
[ -z "$(session "$((x + 1))")" ] || fail "two workers never share a component"
setstate "$(session "$x")" done
dispatch --max 5 --cap 99 --only "$((x + 1))" "$((x + 3))"
[ -n "$(session "$((x + 1))")" ] || fail "the component is free once its worker stops"
[ -z "$(session "$((x + 3))")" ] || fail "an issue waits while another in its area is held"
audit() { python3 -I tools/dispatch run --once --max 0 --cap 99 --no-supervisor "$@" >>"$tmp/dispatch.log" 2>&1; }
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

sdispatch() { python3 -I tools/dispatch run --once --no-audit --cap 99 --max 9 "$@" >>"$tmp/dispatch.log" 2>&1; }
sup() { grep -- "-n applemusicd supervisor" "$FAKE_CLAUDE/launched" || true; }
state="$(git rev-parse --git-common-dir)/am-dispatch"
python3 -I tools/issue log 3 | grep -q "## Sessions" || fail "issue log prints the sessions section"
ls .review/logs/*/index.jsonl >/dev/null 2>&1 || fail "ending workers are archived under .review/logs"
rm "$state/outcomes.jsonl"
issue new bug "Supervised" --area sup/a --priority high >/dev/null
git add -A; git commit -qm x >/dev/null || true
s1=$(ls issues/*-supervised.md | sed 's|issues/0*||; s|-.*||')
python3 -I tools/dispatch brief "$s1" "Mind the gap" >/dev/null
sdispatch --only "$s1"
w1=$(session "$s1")
grep "^$w1 " "$FAKE_CLAUDE/launched" | grep -q "issue #$s1 (Supervised).*Lessons from earlier workers.*From the supervisor for this run.*Mind the gap" ||
  fail "the worker prompt comes from tools/workers/worker.md with the brief appended"
[ ! -e "$state/briefs/$s1.md" ] || fail "a brief is used once"
[ -z "$(sup)" ] || fail "no supervisor without events"
setstate "$w1" done
sdispatch --only "$s1"
grep -q '^status: in-progress' issues/*-supervised.md || fail "a stalled worker goes to the supervisor, not to James"
sup | grep -q "^[^ ]* $repo AM_WORKER= .*stalled: #$s1 Supervised: worker $w1 ended (done)" || fail "the supervisor is woken with the stall"
python3 -c 'import json,sys; assert json.load(open(sys.argv[1]))[sys.argv[2]]["stalled"]' "$state/workers.json" "$s1" || fail "the stall is remembered"
[ ! -e "$state/inbox.jsonl" ] || fail "delivered events leave the inbox"
python3 -I tools/dispatch resume "$s1" "carry on" >/dev/null || fail "resume"
grep "^$w1 $repo/.claude/worktrees/issue-$s1 " "$FAKE_CLAUDE/launched" | grep -q -- "--resume $w1 .*From the supervisor: carry on" ||
  fail "resume continues the worker's own session with the message"
python3 -c 'import json,sys; assert "stalled" not in json.load(open(sys.argv[1]))[sys.argv[2]]' "$state/workers.json" "$s1" || fail "resumed workers are no longer stalled"
issue ask "$s1" "Which way?" >/dev/null
setstate "$w1" done
sdispatch --only "$s1"
[ "$(sup | wc -l)" = 1 ] || fail "a working supervisor isn't woken again"
grep -q "\"kind\": \"finished\", \"text\": \"#$s1 " "$state/inbox.jsonl" || fail "events wait while the supervisor works"
python3 -I tools/actions | grep -q "\[urgent\] Answer #$s1 Supervised: Which way" || fail "a question from a high issue is urgent for James"
sid=$(sup | head -1 | cut -d' ' -f1)
python3 - "$FAKE_CLAUDE/agents.json" "$sid" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
for s in d:
    if s.get("id") == sys.argv[2]: s["status"] = "idle"
json.dump(d, open(sys.argv[1], "w"))
PY
sdispatch --only "$s1"
sup | tail -1 | grep -q -- "--resume $sid .*New events.*finished: #$s1" || fail "an idle supervisor that claude reports as working is resumed with the next batch"
AM_SUPERVISOR=1 issue answer "$s1" "Left, as #2 decided" >/dev/null
git log -1 --format=%s | grep -q "^#$s1: Answer by the supervisor$" || fail "supervisor answers are marked"
grep -q "^- A (supervisor): Left" issues/*-supervised.md || fail "supervisor answers are marked in the issue"
issue ask "$s1" "Really?" >/dev/null && issue answer "$s1" "Yes" >/dev/null
sdispatch --only "$s1" --max 0
[ "$(grep -c "james: James answered a question on #$s1" "$state/events.log")" = 1 ] ||
  fail "James's answers are events, the supervisor's are not"
python3 -I tools/actions add playback:1 "Allow playback" --priority high >/dev/null
python3 -I tools/actions | grep -q "\[high\] Allow playback" || fail "added actions are listed by priority"
python3 -I tools/actions note "manual:4" "Needs a phone" --priority urgent --quiet >/dev/null
python3 -I tools/actions | grep -A1 "\\[urgent\\] #4 " | grep -q "supervisor: Needs a phone" || fail "notes raise and annotate derived actions"
grep -q "Allow playback" .review/ACTIONS.md || fail "ACTIONS.md is rendered"
python3 -I tools/actions done playback:1 >/dev/null
python3 -I tools/actions | grep -q "Allow playback" && fail "done clears an added action"
python3 -I tools/actions done "manual:4" >/dev/null 2>&1 && fail "derived actions clear with their issue"
echo "- New lesson" >>tools/workers/worker.md
python3 -I tools/dispatch commit "Add a lesson" tools/workers/worker.md >/dev/null || fail "commit"
git log -1 --format=%s | grep -q "^Supervisor: Add a lesson$" || fail "supervisor commits are marked"
python3 -I tools/dispatch commit "No" tools/issue >/dev/null 2>&1 && fail "the supervisor commits only prompts and skills"
issue new bug "Stalls" --area sup/b >/dev/null
git add -A; git commit -qm x >/dev/null || true
s2=$(ls issues/*-stalls.md | sed 's|issues/0*||; s|-.*||')
sdispatch --only "$s2"
setstate "$(session "$s2")" done
sdispatch --only "$s2"
AM_STALL_TIMEOUT=0 sdispatch --only "$s2" --max 0
grep -q '^status: blocked' issues/*-stalls.md && grep -q "supervisor didn't take it over" issues/*-stalls.md ||
  fail "an unhandled stall goes to James"
usage() {
  printf 'Current session: %s%% used · resets 11:59pm (Europe/London)\nCurrent week (all models): %s%% used · resets Dec 31, 5:59pm (Europe/London)\n' "$1" "$2" >"$tmp/usage.txt"
  [ ! -e "$state/usage.json" ] || python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); d["at"]=0; json.dump(d, open(sys.argv[1], "w"))' "$state/usage.json"
}
python3 - "$FAKE_CLAUDE/agents.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
for x in d:
    if x.get("state") == "working": x["state"] = "done"
json.dump(d, open(sys.argv[1], "w"))
PY
sdispatch --max 0
export AM_USAGE_FILE="$tmp/usage.txt"
issue new bug "Usage low" --area usea/x --priority normal >/dev/null
issue new bug "Usage high" --area useb/x --priority high >/dev/null
issue new bug "Usage high two" --area usec/x --priority high >/dev/null
git add -A; git commit -qm x >/dev/null || true
u1=$(ls issues/*-usage-low.md | sed 's|issues/0*||; s|-.*||')
usage 95 10
sdispatch --only "$u1" "$((u1 + 1))" "$((u1 + 2))"
[ -z "$(session "$u1")$(session "$((u1 + 1))")" ] || fail "no workers start near the session limit"
python3 -I tools/actions | grep -q "\\[high\\] Claude usage is stop" || fail "James hears the dispatcher stopped for usage"
grep -q "usage: usage is now stop" "$state/events.log" || fail "the supervisor hears about usage"
usage 80 10
sdispatch --only "$u1" "$((u1 + 1))" "$((u1 + 2))"
[ -z "$(session "$u1")" ] && [ -n "$(session "$((u1 + 1))")" ] && [ -z "$(session "$((u1 + 2))")" ] ||
  fail "tight usage runs one worker on high priority issues only"
printf 'Current session: 85%% used · resets 11:59pm (Europe/London)\nCurrent week (all models): 10%% used · resets Dec 31, 5:59pm (Europe/London)\n' >"$tmp/usage.txt"
python3 -I tools/dispatch usage | grep -q "^usage: session 85%.* → tight" || fail "dispatch usage rechecks at once"
python3 -I tools/actions | grep -q "Claude usage is tight (session 85%" || fail "the usage item shows the newest numbers"
usage 10 10
sdispatch --only "$u1" "$((u1 + 1))" "$((u1 + 2))"
[ -n "$(session "$u1")" ] && [ -n "$(session "$((u1 + 2))")" ] || fail "normal usage runs everything again"
python3 -I tools/actions | grep -q "Claude usage" && fail "the usage item clears"
python3 -I tools/dispatch status | grep "^usage: session 10%" >/dev/null || fail "status shows usage"
issue new bug "Pace low" --area pacea/x --priority normal >/dev/null
issue new bug "Pace high" --area paceb/x --priority high >/dev/null
issue new bug "Pace high two" --area pacec/x --priority high >/dev/null
git add -A; git commit -qm x >/dev/null || true
p1=$(ls issues/*-pace-low.md | sed 's|issues/0*||; s|-.*||')
usage 10 80
sdispatch --ignore-pace --high-only --only "$p1" "$((p1 + 1))" "$((p1 + 2))"
[ -z "$(session "$p1")" ] && [ -n "$(session "$((p1 + 1))")" ] && [ -n "$(session "$((p1 + 2))")" ] ||
  fail "--ignore-pace runs several workers and --high-only keeps them to high priority issues"
python3 -I tools/dispatch usage --ignore-pace | grep -q "→ normal" || fail "--ignore-pace is not tight for the week's pace"
python3 -I tools/dispatch usage | grep -q "→ tight" || fail "the week's pace still makes it tight by default"
issue check || fail "check"
echo DISPATCH-TEST-OK
