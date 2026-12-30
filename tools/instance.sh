if [ -n "${BASH_SOURCE[0]:-}" ]; then
  am_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
else
  am_root=$(git rev-parse --show-toplevel)
fi
am_main=$(cd "$(git -C "$am_root" rev-parse --path-format=absolute --git-common-dir)/.." && pwd)
if [ -z "${AM_INSTANCE:-}" ]; then
  if [ "$am_root" = "$am_main" ]; then AM_INSTANCE=main; else AM_INSTANCE=$(basename "$am_root"); fi
fi
if [ "$AM_INSTANCE" = main ]; then
  am_sfx=
  am_port=9333
else
  am_sfx=-$AM_INSTANCE
  am_port=$((9400 + $(cksum <<<"$AM_INSTANCE" | cut -d' ' -f1) % 500))
fi
am_tmp=${TMPDIR:-/tmp}
am_run=${XDG_RUNTIME_DIR:-/tmp}
am_fake_socket=$am_tmp/applemusicd-fake$am_sfx.sock
am_lock() {
  local file="$am_run/applemusicd-$1.lock"
  exec {am_lock_fd}>"$file"
  flock -n "$am_lock_fd" || { echo "waiting for the $1 lock ($file)" >&2; flock "$am_lock_fd"; }
}
am_main_only() {
  [ "$AM_INSTANCE" = main ] && return 0
  echo "$1 uses the real daemon, which belongs to the maintainer's session; run it from the main checkout (instance $AM_INSTANCE)" >&2
  exit 2
}
