#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
pkill -x applemusic-gtk || true
nix develop -c cargo build -q -p applemusic-gtk
setsid target/debug/applemusic-gtk >"${TMPDIR:-/tmp}/applemusic-gtk.log" 2>&1 </dev/null &
sleep 2.5
if [ "${FLOAT:-1}" = 1 ]; then
  swaymsg '[app_id=dev.applemusicd.Player] floating enable, resize set 1100 720' >/dev/null
  sleep 0.7
fi
