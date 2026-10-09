#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/env.sh"
pid=$(am_pid)
[ -n "$pid" ] || { echo "app not running; start it with AMGTK_FRAMES=1 run-gui.sh" >&2; exit 1; }
ticks() { awk '{print $14+$15}' "/proc/$pid/stat"; }
height=${HEIGHT:-720}
am_lock measure
echo "load before: $(cut -d' ' -f1-3 /proc/loadavg)"
for w in ${WIDTHS:-900 1100 600 1100 600 1100}; do
  lines=$(wc -l <"$AM_LOG")
  a=$(ticks)
  swaymsg "$AM_SEL resize set $w $height" >/dev/null
  sleep "${SETTLE:-2}"
  b=$(ticks)
  worst=$(tail -n +"$((lines + 1))" "$AM_LOG" | grep -oE '^\[(frame [0-9]+|stall)\][^0-9]*[0-9.]+ ms' | grep -oE '[0-9.]+ ms' | sort -n | tail -1 || true)
  printf '%5s px: %4d ms CPU, worst frame %s\n' "$w" $(((b - a) * 10)) "${worst:-<16 ms}"
done
