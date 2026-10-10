#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/instance.sh"
am_main_only dev-daemon.sh
code=$am_root
if [ -n "${1:-}" ]; then
  code=$am_root/.claude/worktrees/issue-$1
  [ -d "$code" ] || { echo "no worktree for #$1 ($code)" >&2; exit 1; }
  echo "running #$1's daemon ($(git -C "$code" branch --show-current)) on your state; tools/dev-daemon.sh goes back to master"
fi
cd "$code/daemon"
log="${TMPDIR:-/tmp}/applemusicd-dev.log"
runtime="${XDG_RUNTIME_DIR:-/tmp/applemusicd-$(id -u)}"
pid=$(pgrep -f 'electron/dist/electron \.$' | head -1 || true)
if [ -n "$pid" ]; then
  kill "$pid"
  for _ in $(seq 40); do [ -S "$runtime/applemusicd/socket" ] || break; sleep 0.25; done
fi
setsid env APPLEMUSICD_STATE_DIR="$am_root/daemon/.state" APPLEMUSICD_DEBUG_PORT="${APPLEMUSICD_DEBUG_PORT:-9333}" nix develop -c npm start >"$log" 2>&1 </dev/null &
for _ in $(seq 80); do grep -q 'engine ready' "$log" 2>/dev/null && break; sleep 0.5; done
tail -2 "$log"
echo "log: $log"
