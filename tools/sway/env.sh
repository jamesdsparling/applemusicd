am_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
am_headless_env="${XDG_RUNTIME_DIR:-/tmp}/applemusicd-headless.env"
if [ "${AM_HEADLESS:-1}" = 1 ]; then
  if ! { [ -f "$am_headless_env" ] && (set -a; . "$am_headless_env"; swaymsg -t get_version >/dev/null 2>&1); }; then
    "$am_root/tools/sway/headless.sh" start >/dev/null
  fi
  set -a; . "$am_headless_env"; set +a
  AM_APP_ID=dev.applemusicd.Player.Headless
else
  AM_APP_ID=dev.applemusicd.Player
fi
AM_SEL="[app_id=$AM_APP_ID]"
AM_LOG="${TMPDIR:-/tmp}/$AM_APP_ID.log"
am_pid() { swaymsg -t get_tree | jq -r ".. | objects | select(.app_id? == \"$AM_APP_ID\") | .pid" | head -1; }
am_rect() { swaymsg -t get_tree | jq -r ".. | objects | select(.app_id? == \"$AM_APP_ID\") | .rect | \"\(.x) \(.y) \(.width) \(.height)\"" | head -1; }
