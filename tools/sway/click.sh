#!/usr/bin/env bash
set -euo pipefail
dx=${1:?usage: click.sh <x> <y> [button1|button3]}
dy=${2:?usage: click.sh <x> <y> [button1|button3]}
button=${3:-button1}
AM_HEADLESS=${AM_HEADLESS:-0}
. "$(dirname "$0")/env.sh"
[ "$AM_APP_ID" = dev.applemusicd.Player ] || { echo "pointer input does not work headless; use action.sh or type.sh" >&2; exit 2; }
read -r x y _ < <(am_rect)
swaymsg "seat - cursor set $((x + dx)) $((y + dy))" >/dev/null
sleep 0.1
swaymsg "seat - cursor press $button" >/dev/null
sleep 0.08
swaymsg "seat - cursor release $button" >/dev/null
