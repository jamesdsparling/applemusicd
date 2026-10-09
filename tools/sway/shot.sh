#!/usr/bin/env bash
set -euo pipefail
out=${1:?usage: shot.sh <out.png>}
rect=$(swaymsg -t get_tree | jq -r '.. | objects | select(.app_id? == "dev.applemusicd.Player") | .rect | "\(.x),\(.y) \(.width)x\(.height)"' | head -1)
nix shell nixpkgs#grim -c grim -g "$rect" "$out"
