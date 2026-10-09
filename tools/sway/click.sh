#!/usr/bin/env bash
set -euo pipefail
dx=${1:?usage: click.sh <x> <y> [button1|button3]}
dy=${2:?usage: click.sh <x> <y> [button1|button3]}
button=${3:-button1}
read -r x y < <(swaymsg -t get_tree | jq -r '.. | objects | select(.app_id? == "dev.applemusicd.Player") | "\(.rect.x) \(.rect.y)"' | head -1)
swaymsg "seat - cursor set $((x + dx)) $((y + dy))" >/dev/null
sleep 0.1
swaymsg "seat - cursor press $button" >/dev/null
sleep 0.08
swaymsg "seat - cursor release $button" >/dev/null
