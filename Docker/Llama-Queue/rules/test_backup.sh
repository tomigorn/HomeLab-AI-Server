#!/usr/bin/env bash
# fastpi or ai-server, any folder: bash test_backup.sh (fake folders)
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"; t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
run() { TEST=1 SRC="$t/src" MOUNT="$t" DEST="$t/dest" KEEP=2 sh "$here/ai-rules-backup"; }
ok() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; exit 1; fi; }
ok "no rules folder: refuses" '! run 2>/dev/null'
mkdir -p "$t/src/rules/a"; echo one > "$t/src/rules/a/x.toml"
run > /dev/null; ok "first copy" '[ "$(ls "$t/dest" | wc -l)" = 1 ]'
ok "unchanged: no new copy" 'run | grep -q unchanged && [ "$(ls "$t/dest" | wc -l)" = 1 ]'
for i in 2 3; do sleep 1; echo "$i" > "$t/src/rules/a/x.toml"; run > /dev/null; done
ok "keeps the newest two" '[ "$(ls "$t/dest" | wc -l)" = 2 ] && [ "$(cat "$t/dest/$(ls "$t/dest" | tail -1)/rules/a/x.toml")" = 3 ]'
