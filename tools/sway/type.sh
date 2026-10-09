#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/env.sh"
swaymsg "$AM_SEL focus" >/dev/null
sleep 0.2
nix shell nixpkgs#wtype -c wtype -M shift -m shift -s 50 "$@"
