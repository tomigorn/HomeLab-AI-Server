#!/usr/bin/env bash
# Tests ai-webui-backup.sh against a fake data dir and fake mounts (no Open WebUI, no root). Run: bash test.sh
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
mkdir -p "$d/bin" "$d/src/uploads" "$d/bulk"
printf '#!/bin/sh\nexit 0\n' > "$d/bin/mountpoint"; chmod +x "$d/bin/mountpoint"
sqlite3 "$d/src/webui.db" "pragma journal_mode=wal; create table chat(id integer primary key, body text); create table alembic_version(v text); insert into alembic_version values('abc');" >/dev/null
sqlite3 "$d/src/webui.db" "insert into chat(body) values ('keep-me'),('SECRETMARKER-$(head -c 3000 /dev/zero | tr '\0' x)');"
echo "upload" > "$d/src/uploads/f1"
run() { env SRC="$d/src" BULK="$d/bulk" STATE="$d/state/last-success" "$@" bash "$here/ai-webui-backup.sh"; }
cur="$d/bulk/ai/webui-backup/current"

# 1 fail closed: BULK is a plain directory, not a mountpoint
run >/dev/null 2>&1 && bad "unmounted: exit code should be non-zero" || ok "unmounted: exits non-zero"
[ -e "$d/bulk/ai" ] && bad "unmounted: something was written" || ok "unmounted: nothing written"
[ -e "$d/state/last-success" ] && bad "unmounted: state written" || ok "unmounted: no success time"

# 2 first backup (mount faked)
PATH="$d/bin:$PATH" run >/dev/null 2>&1 && ok "backup runs" || bad "backup failed"
[ "$(sqlite3 "$cur/webui.db" 'pragma integrity_check')" = ok ] && ok "copy integrity ok" || bad "copy integrity"
[ "$(sqlite3 "$cur/webui.db" 'select count(*) from chat')" = 2 ] && ok "copy has 2 chats" || bad "copy chat count"
[ -f "$cur/uploads/f1" ] && ok "uploads copied" || bad "uploads missing"
[ "$(stat -c %a "$cur/webui.db")" = 600 ] && ok "db mode 600" || bad "db mode"
[ "$(stat -c %a "$d/bulk/ai/webui-backup")" = 700 ] && ok "dir mode 700" || bad "dir mode"
[ -s "$d/state/last-success" ] && ok "success time written" || bad "no success time"

# 3 delete a chat, back up again: marker gone from the copy, exactly one copy left
sqlite3 "$d/src/webui.db" "pragma secure_delete=off; delete from chat where body like 'SECRETMARKER%'; pragma wal_checkpoint(truncate);" >/dev/null
grep -q SECRETMARKER "$d/src/webui.db" && ok "marker still in live free pages (precondition)" || bad "precondition: marker not in live file"
PATH="$d/bin:$PATH" run >/dev/null 2>&1 && ok "second backup runs" || bad "second backup failed"
grep -rq SECRETMARKER "$d/bulk" && bad "deleted chat still in backup" || ok "deleted chat gone from backup"
[ "$(sqlite3 "$cur/webui.db" 'pragma freelist_count')" = 0 ] && ok "no free pages" || bad "free pages in copy"
[ "$(ls "$d/bulk/ai/webui-backup")" = current ] && ok "exactly one copy" || bad "leftovers: $(ls "$d/bulk/ai/webui-backup")"

# 4 broken source: old copy stays, no leftovers, success time unchanged
t1=$(cat "$d/state/last-success"); sleep 1
echo "not a database" > "$d/src/webui.db"; rm -f "$d/src/webui.db-wal" "$d/src/webui.db-shm"
PATH="$d/bin:$PATH" run >/dev/null 2>&1 && bad "broken source: should fail" || ok "broken source: exits non-zero"
[ "$(sqlite3 "$cur/webui.db" 'select count(*) from chat')" = 1 ] && ok "old copy kept" || bad "old copy lost"
[ "$(ls "$d/bulk/ai/webui-backup")" = current ] && ok "no tmp leftovers" || bad "leftovers"
[ "$(cat "$d/state/last-success")" = "$t1" ] && ok "success time unchanged" || bad "success time moved"

# 5 --check prints counts only
out=$(bash "$here/ai-webui-backup.sh" --check "$cur" 2>&1)
echo "$out" | grep -qx 'integrity_check: ok' && echo "$out" | grep -qx 'chat: 1' && ok "--check output" || bad "--check output: $out"
echo "$out" | grep -q keep-me && bad "--check leaked a row" || ok "--check shows no rows"
[ $fail = 0 ] && echo "all ok" || { echo FAILED; exit 1; }
