#!/bin/sh
# Lint issue files: frontmatter present, file name matches id, ids unique; open issues need
# title, status and owns, and their depends must name existing issues.
# Usage: tools/team/lint.sh
set -eu
. "$(dirname "$0")/lib.sh"
errs=$(mktemp); ids=$(mktemp)
trap 'rm -f "$errs" "$ids"' EXIT
for f in "$ROOT"/issues/[0-9]*.md "$ROOT"/issues/closed/[0-9]*.md; do
    [ -e "$f" ] || continue
    rel=${f#"$ROOT"/}
    head -1 "$f" | grep -q '^---$' || { echo "$rel: no frontmatter" >>"$errs"; continue; }
    field() { awk 'NR == 1 { next } /^---$/ { exit } 1' "$f" | sed -n "s/^$1: *//p" | head -1; }
    id=$(field id)
    [ -n "$id" ] || { echo "$rel: no id" >>"$errs"; continue; }
    case "$(basename "$f")" in "$(printf '%04d' "$id")"-*.md) ;; *) echo "$rel: file name does not match id $id" >>"$errs" ;; esac
    echo "$id" >>"$ids"
    case "$f" in */closed/*) continue ;; esac
    for k in title status owns; do [ -n "$(field "$k")" ] || echo "$rel: no $k" >>"$errs"; done
    case "$(field status)" in open) ;; *) echo "$rel: open issue with status $(field status) (move closed ones to issues/closed/)" >>"$errs" ;; esac
    for dep in $(field depends | tr ',' ' '); do
        [ "$dep" = none ] || issue_file "$dep" >/dev/null || echo "$rel: depends on missing #$dep" >>"$errs"
    done
done
sort "$ids" | uniq -d | sed 's/^/duplicate id /' >>"$errs"
if [ -s "$errs" ]; then cat "$errs" >&2; exit 1; fi
echo "issues OK"
