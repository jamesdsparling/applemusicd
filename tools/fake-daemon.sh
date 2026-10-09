#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/instance.sh"
cd "$am_root"
socket="${1:-$am_fake_socket}"
pkill -f -- "fake-main\.js --socket $socket\$" || true
sleep 0.3
setsid nix develop -c node daemon/src/fake-main.js --socket "$socket" >"${socket%.sock}.log" 2>&1 </dev/null &
for _ in $(seq 50); do [ -S "$socket" ] && break; sleep 0.1; done
echo "APPLEMUSICD_SOCKET=$socket"
