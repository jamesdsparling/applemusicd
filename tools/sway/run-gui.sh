#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/env.sh"
cd "$am_root"
profile=debug
[ -n "${RELEASE:-}" ] && profile=release
nix develop -c cargo build -q -p applemusic-gtk ${RELEASE:+--release}
bin=target/$profile/applemusic-gtk
pid=$(am_pid)
[ -n "$pid" ] && kill "$pid" && for _ in $(seq 30); do [ -z "$(am_pid)" ] && break; sleep 0.1; done
args=()
envs=()
if [ "$AM_APP_ID" != dev.applemusicd.Player ]; then
  args+=(--gapplication-app-id="$AM_APP_ID")
  envs+=(GSETTINGS_BACKEND=memory)
fi
[ "$AM_INSTANCE" = main ] || FAKE=${FAKE:-1}
if [ "${FAKE:-0}" = 1 ]; then
  envs+=("$(tools/fake-daemon.sh "$am_tmp/applemusicd-fake-$AM_APP_ID.sock" | tail -1)")
  echo "fake daemon: ${envs[-1]}"
fi
wrap=()
[ "${LOWEND:-0}" = 1 ] && wrap=(systemd-run --user --scope -q -p CPUQuota=25% taskset -c 0)
setsid env "${envs[@]}" "${wrap[@]}" "$bin" "${args[@]}" >"$AM_LOG" 2>&1 </dev/null &
for _ in $(seq 100); do [ -n "$(am_pid)" ] && break; sleep 0.1; done
if [ "$AM_APP_ID" != dev.applemusicd.Player ] || [ "${FLOAT:-1}" = 1 ]; then
  size=${AM_SIZE:-}
  [ -z "$size" ] && [ "${SIZE:-size}" != size ] && size=$SIZE
  swaymsg "$AM_SEL floating enable, resize set ${size:-1100 720}, move position 0 0" >/dev/null
fi
sleep "${SETTLE:-1.5}"
echo "pid $(am_pid) app-id $AM_APP_ID log $AM_LOG"
