#!/usr/bin/env bash
set -euo pipefail
. "$(dirname "$0")/../instance.sh"
env_file="$am_run/applemusicd-headless$am_sfx.env"
conf="$am_run/applemusicd-headless$am_sfx.conf"
case "${1:-start}" in
start)
  if [ -f "$env_file" ] && (set -a; . "$env_file"; swaymsg -t get_version >/dev/null 2>&1); then
    cat "$env_file"; exit 0
  fi
  rm -f "$env_file"
  cat >"$conf" <<CONF
output HEADLESS-1 resolution 1920x1200 position 0 0
default_border none
for_window [app_id=".*"] floating enable
exec sh -c 'echo "WAYLAND_DISPLAY=\$WAYLAND_DISPLAY SWAYSOCK=\$SWAYSOCK" > $env_file'
CONF
  env -u WAYLAND_DISPLAY -u SWAYSOCK -u DISPLAY WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=gles2 WLR_RENDER_DRM_DEVICE=${AM_DRM_DEVICE:-/dev/dri/renderD128} \
    setsid sway -c "$conf" >"$am_tmp/applemusicd-headless-sway$am_sfx.log" 2>&1 </dev/null &
  for _ in $(seq 50); do [ -s "$env_file" ] && break; sleep 0.1; done
  cat "$env_file"
  ;;
stop)
  if [ -f "$env_file" ]; then
    (set -a; . "$env_file"; swaymsg exit >/dev/null 2>&1 || true)
    rm -f "$env_file"
  fi
  ;;
*) echo "usage: headless.sh [start|stop]" >&2; exit 2 ;;
esac
