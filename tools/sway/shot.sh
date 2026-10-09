#!/usr/bin/env bash
set -euo pipefail
out=${1:?usage: shot.sh <out.png>}
. "$(dirname "$0")/env.sh"
read -r x y w h < <(am_rect)
nix shell nixpkgs#grim -c grim -g "$x,$y ${w}x$h" "$out"
