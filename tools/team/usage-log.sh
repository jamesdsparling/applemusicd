#!/usr/bin/env bash
# usage: usage-log.sh <event> [note...]   appends a usage sample to tools/team/usage-log.tsv
set -euo pipefail
cd "$(dirname "$0")/../.."
log=tools/team/usage-log.tsv
[ -f "$log" ] || printf 'time\tevent\tmode\tsession%%\tweek%%\tnote\n' > "$log"
u=$(tools/workers/usage)
s=$(awk '/^session:/{print $2}' <<<"$u")
w=$(awk '/^week \(all models\)/{print $4}' <<<"$u")
printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$(date -Iseconds)" "${1:?event}" "$(tools/workers/mode)" "$s" "$w" "${*:2}" >> "$log"
tail -1 "$log"
