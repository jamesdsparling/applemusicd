#!/bin/sh
# Set a claim's state: in-progress, review, blocked (waiting on James), approved (reviewer OK, James pending).
# Usage: tools/team/state.sh <id> <state>
set -eu
. "$(dirname "$0")/lib.sh"
id=$(norm_id "${1:?usage: state.sh ID STATE}"); st=${2:?usage: state.sh ID STATE}
case "$st" in in-progress|review|blocked|approved) ;; *) die "unknown state $st" ;; esac
[ -e "$CLAIMS/$id" ] || die "#$id is not claimed"
sed -i "s/^state=.*/state=$st/" "$CLAIMS/$id"
echo "#$id: $st"
