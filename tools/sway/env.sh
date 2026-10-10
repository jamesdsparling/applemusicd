if [ -n "${BASH_SOURCE[0]:-}" ]; then . "$(dirname "${BASH_SOURCE[0]}")/../instance.sh"; else . "$(git rev-parse --show-toplevel)/tools/instance.sh"; fi
am_headless_env="$am_run/applemusicd-headless$am_sfx.env"
if [ "${AM_HEADLESS:-1}" = 1 ]; then
  if ! { [ -f "$am_headless_env" ] && (set -a; . "$am_headless_env"; swaymsg -t get_version >/dev/null 2>&1); }; then
    "$am_root/tools/sway/headless.sh" start >/dev/null
  fi
  set -a; . "$am_headless_env"; set +a
  AM_APP_ID=dev.applemusicd.Player.Headless
  [ "$AM_INSTANCE" = main ] || AM_APP_ID=$AM_APP_ID.i${AM_INSTANCE//-/_}
else
  AM_APP_ID=dev.applemusicd.Player
  [ "$AM_INSTANCE" = main ] || AM_APP_ID=$AM_APP_ID.i${AM_INSTANCE//-/_}
fi
AM_SEL="[app_id=$AM_APP_ID]"
AM_LOG="$am_tmp/$AM_APP_ID.log"
am_pid() { swaymsg -t get_tree | jq -r ".. | objects | select(.app_id? == \"$AM_APP_ID\") | .pid" | head -1; }
am_rect() { swaymsg -t get_tree | jq -r ".. | objects | select(.app_id? == \"$AM_APP_ID\") | .rect | \"\(.x) \(.y) \(.width) \(.height)\"" | head -1; }
