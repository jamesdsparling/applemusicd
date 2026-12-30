#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -f .claude/team.conf ]; then
    command -v team >/dev/null || PATH="$(. .claude/team.conf; echo "$TEAM_KIT_REPO")/plugins/team/bin:$PATH"
    out=$(team lint 2>&1) || { echo "$out"; exit 1; }
    out=$(tools/test-guard.sh 2>&1) || { echo "$out"; exit 1; }
fi
nix develop -c bash -c '
set -euo pipefail
if ! cargo fmt --all --check; then echo "run: cargo fmt --all"; exit 1; fi
out=$(cargo clippy -q --workspace --all-targets 2>&1) || { echo "$out"; exit 1; }
if grep -qE "^(warning|error)" <<<"$out"; then echo "$out"; exit 1; fi
out=$(cargo test -q --workspace 2>&1) || { echo "$out" | grep -E "FAILED|panicked|error" | head -40; exit 1; }
cd daemon
out=$(npm test 2>&1) || { echo "$out" | grep -E "^not ok|# fail"; exit 1; }
echo "$out" | grep -E "^# (pass|fail)"
'
echo CHECK-OK
