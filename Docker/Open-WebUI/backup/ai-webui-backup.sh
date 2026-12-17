#!/usr/bin/env bash
# Nightly: ONE consistent, vacuumed, integrity-checked copy of Open WebUI's chat data on the encrypted WD (/srv/bulk), replacing the old one. Needs root.
# --check <dir>: integrity, free pages and table row counts of a copy (counts only, never rows). Never reads chat rows.
set -euo pipefail
umask 077
SRC=${SRC:-/srv/webui/data}
BULK=${BULK:-/srv/bulk}
DEST=${DEST:-$BULK/ai/webui-backup}
STATE=${STATE:-/var/lib/ai-webui-backup/last-success}

check_db() {
    [[ $(sqlite3 "$1" 'pragma integrity_check') == ok ]] || return 1
    [[ $(sqlite3 "$1" 'pragma freelist_count') == 0 ]] || return 1
    [[ $(sqlite3 "$1" 'select count(*) from sqlite_master') -gt 0 ]]
}

if [[ ${1:-} == --check ]]; then
    db=${2:?usage: --check <backup dir>}/webui.db
    echo "integrity_check: $(sqlite3 "$db" 'pragma integrity_check')"
    echo "freelist_count: $(sqlite3 "$db" 'pragma freelist_count')"
    for t in $(sqlite3 "$db" "select name from sqlite_master where type='table' and name not like 'sqlite_%' order by name"); do
        echo "$t: $(sqlite3 "$db" "select count(*) from \"$t\"")"
    done
    echo "uploads files: $(find "$2/uploads" -type f 2>/dev/null | wc -l)"
    exit 0
fi

mountpoint -q "$BULK" || { echo "fail: $BULK is not mounted, nothing written" >&2; exit 2; }
mkdir -p "$DEST"; chmod 700 "$DEST"
rm -rf "$DEST"/new.* "$DEST"/old.*
new=$DEST/new.$$
mkdir "$new"
trap 'rm -rf "$new"' EXIT

# VACUUM INTO writes a consistent snapshot without free pages (deleted chats leave no remains in it)
sqlite3 -cmd '.timeout 60000' "$SRC/webui.db" "VACUUM INTO '$new/webui.db'"
check_db "$new/webui.db" || { echo "fail: the new copy did not pass its check, old copy kept" >&2; exit 3; }
[[ -d $SRC/uploads ]] && cp -a "$SRC/uploads" "$new/uploads"
chmod -R go-rwx "$new"
sync -f "$new"

# the old copy goes only now that the new one passed
[[ -d $DEST/current ]] && mv -T "$DEST/current" "$DEST/old.$$"
mv -T "$new" "$DEST/current"
rm -rf "$DEST/old.$$"

mkdir -p "$(dirname "$STATE")"
date +%s > "$STATE.tmp" && mv "$STATE.tmp" "$STATE"
echo "ok: backup $(date -u +%FT%TZ)"
