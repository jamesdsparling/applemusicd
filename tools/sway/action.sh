#!/usr/bin/env bash
set -euo pipefail
name=${1:?usage: action.sh [app.|win.]<action> [string-arg]}
. "$(dirname "$0")/env.sh"
path=/${AM_APP_ID//.//}
case "$name" in
app.*) name=${name#app.} ;;
win.*) name=${name#win.}; path=$path/window/1 ;;
*) path=$path/window/1 ;;
esac
param='[]'
[ $# -ge 2 ] && param="[<\"$2\">]"
lines=$(wc -l <"$AM_LOG" 2>/dev/null || echo 0)
gdbus call --session --dest "$AM_APP_ID" --object-path "$path" --method org.gtk.Actions.Activate "$name" "$param" '{}' >/dev/null
sleep "${SETTLE:-0.5}"
tail -n +"$((lines + 1))" "$AM_LOG" 2>/dev/null | grep -v '^$' | grep -v 'Gdk-WARNING' || true
