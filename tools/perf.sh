#!/usr/bin/env bash
set -euo pipefail
secs=${1:?usage: perf.sh <seconds> [trigger command...]}
shift
. "$(dirname "$0")/sway/env.sh"
pid=$(am_pid)
[ -n "$pid" ] || { echo "app not running" >&2; exit 1; }
out="$am_tmp/applemusic-perf$am_sfx"
am_lock measure
echo "load before: $(cut -d' ' -f1-3 /proc/loadavg)"
mkdir -p "$out"
nix shell nixpkgs#perf -c perf record -q -F "${FREQ:-4000}" -g --call-graph dwarf,16384 -p "$pid" -o "$out/perf.data" -- sleep "$secs" 2>/dev/null &
rec=$!
sleep 0.5
[ $# -gt 0 ] && "$@"
wait "$rec"
nix shell nixpkgs#perf -c perf script -i "$out/perf.data" 2>/dev/null >"$out/perf.txt"
python3 -I "$am_root/tools/perf-report.py" "$out/perf.txt" "${TOP:-40}" "${FREQ:-4000}"
echo "raw: $out/perf.txt"
