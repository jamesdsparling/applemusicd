#!/usr/bin/env bash
set -euo pipefail
swaymsg '[app_id=dev.applemusicd.Player] focus' >/dev/null
sleep 0.2
nix shell nixpkgs#wtype -c wtype "$@"
