#!/bin/sh
# Show the board: open issues with state, owner, dependency readiness, priority and resources.
# Usage: tools/team/status.sh [--all]
set -eu
. "$(dirname "$0")/lib.sh"
printf '%-5s %-12s %-10s %-5s %-8s %-10s %s\n' ID STATE OWNER READY PRI RES TITLE
files="$ROOT/issues/[0-9]*.md"
[ "${1:-}" = --all ] && files="$files $ROOT/issues/closed/[0-9]*.md"
for f in $files; do
    [ -e "$f" ] || continue
    id=$(norm_id "$(basename "$f" | cut -c1-4)")
    state=$(issue_field "$id" status)
    owner=-
    if [ -e "$CLAIMS/$id" ]; then state=$(claim_field "$id" state); owner=$(claim_field "$id" owner); fi
    [ "$state" = open ] && is_human "$id" && state=needs-human
    [ "$state" = open ] && [ -z "$(issue_field "$id" owns)" ] && state=no-owns
    ready=yes
    for dep in $(issue_field "$id" depends | tr ',' ' '); do
        [ "$dep" = none ] || [ "$(issue_field "$dep" status)" = done ] || ready=no
    done
    res=$(issue_field "$id" resources); [ -n "$res" ] || res=-
    printf '%-5s %-12s %-10s %-5s %-8s %-10s %s\n' "$id" "$state" "$owner" "$ready" \
        "$(issue_field "$id" priority)" "$res" "$(issue_title "$id")"
done
