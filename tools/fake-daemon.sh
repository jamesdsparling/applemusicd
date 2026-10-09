#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
socket="${1:-${TMPDIR:-/tmp}/applemusicd-fake.sock}"
pkill -f '^node daemon/src/fake-main' || true
sleep 0.3
setsid nix develop -c node daemon/src/fake-main.js --socket "$socket" >"${TMPDIR:-/tmp}/applemusicd-fake.log" 2>&1 </dev/null &
for _ in $(seq 50); do [ -S "$socket" ] && break; sleep 0.1; done
echo "APPLEMUSICD_SOCKET=$socket"
