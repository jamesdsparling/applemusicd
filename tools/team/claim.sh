#!/bin/sh
# Claim a task: checks dependencies, owns overlap and resources, then creates .worktrees/<id> on
# branch issue/<id> (reusing the branch if it exists: rejected or answered work) and runs
# tools/worktree-setup.sh (reflinked target/, linked node_modules).
# Usage: tools/team/claim.sh <id> <teammate-name>
set -eu
. "$(dirname "$0")/lib.sh"
id=$(norm_id "${1:?usage: claim.sh ID NAME}"); owner=${2:?usage: claim.sh ID NAME}
issue_file "$id" >/dev/null || die "no issue $id in issues/"
is_human "$id" && die "#$id is needs-human: agents must not claim it"
is_closed "$id" && die "#$id is already $(issue_field "$id" status)"
[ -n "$(issue_field "$id" owns)" ] || die "#$id has no owns line; ask the supervisor to add one"

lock
[ -e "$CLAIMS/$id" ] && die "#$id is already claimed by $(claim_field "$id" owner) (state $(claim_field "$id" state))"

for dep in $(issue_field "$id" depends | tr ',' ' '); do
    [ "$dep" = none ] && continue
    [ "$(issue_field "$dep" status)" = done ] || die "#$id depends on #$dep, which is not merged yet"
done

owns=$(issue_field "$id" owns); res=$(issue_field "$id" resources)
for other in $(active_claims); do
    globs_overlap "$owns" "$(issue_field "$other" owns)" \
        && die "#$id overlaps files owned by in-flight #$other ($(claim_field "$other" owner)); pick another task"
    resources_conflict "$res" "$(issue_field "$other" resources)" \
        && die "#$id needs resources ($res) that conflict with in-flight #$other; pick another task"
done

wt="$WORKTREES/$id"
if [ -d "$wt" ]; then
    :
elif git -C "$ROOT" rev-parse -q --verify "refs/heads/issue/$id" >/dev/null; then
    git -C "$ROOT" worktree add -q "$wt" "issue/$id"
else
    git -C "$ROOT" worktree add -q -b "issue/$id" "$wt" "$MAIN"
fi
"$ROOT/tools/worktree-setup.sh" "$wt" >/dev/null || die "#$id: tools/worktree-setup.sh failed in $wt (tooling problem: report it)"
cat > "$CLAIMS/$id" <<CLAIM
owner=$owner
branch=issue/$id
worktree=$wt
state=in-progress
claimed=$(date -u +%Y-%m-%dT%H:%M:%SZ)
CLAIM
echo "claimed #$id for $owner"
echo "worktree: $wt  (branch issue/$id)"
echo "you may edit only: $owns"
[ -n "$res" ] && echo "resources: $res"
exit 0
