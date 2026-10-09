#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
nix develop -c bash -c '
set -euo pipefail
cargo fmt --all
out=$(cargo clippy -q --workspace --all-targets 2>&1) || { echo "$out"; exit 1; }
if grep -qE "^(warning|error)" <<<"$out"; then echo "$out"; exit 1; fi
out=$(cargo test -q --workspace 2>&1) || { echo "$out" | grep -E "FAILED|panicked|error" | head -40; exit 1; }
cd daemon
out=$(npm test 2>&1) || { echo "$out" | grep -E "^not ok|# fail"; exit 1; }
echo "$out" | grep -E "^# (pass|fail)"
'
echo CHECK-OK
