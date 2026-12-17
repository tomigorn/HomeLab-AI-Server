#!/usr/bin/env bash
# Checks ai-health.sh against a fake rasdaemon DB and a fake docker. Run: bash scripts/health/test_health.sh
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
mkdir "$d/bin"; printf '#!/bin/sh\necho "true healthy"\n' > "$d/bin/docker"; chmod +x "$d/bin/docker"
db="$d/ras.db"
sqlite3 "$db" "create table mc_event (id integer primary key, timestamp text, err_count integer, err_type text); create table mce_record (id integer primary key, timestamp text, status integer);
insert into mc_event(timestamp,err_count,err_type) values (datetime('now','-2 hours')||' +0000',3,'Corrected'),(datetime('now','-3 days')||' +0000',5,'Corrected'),(datetime('now','-1 hours')||' +0000',1,'Uncorrected');
insert into mce_record(timestamp,status) values (datetime('now','-1 hours')||' +0000',-5476377146882523136),(datetime('now','-2 hours')||' +0000',-8358680620636307264);"
echo 1700000000 > "$d/last-success"
PATH="$d/bin:$PATH" OUT="$d/out.prom" RAS_DB="$db" BACKUP_STATE="$d/last-success" bash "$here/ai-health.sh"
fail=0
check() { grep -qxF -- "$1" "$d/out.prom" && echo "ok   $1" || { echo "FAIL missing: $1"; fail=1; }; }
check 'ai_health_container_up{name="open-webui"} 1'
check 'ai_health_container_up{name="llama-queue"} 1'
check 'ai_health_ecc_corrected_24h 3'
check 'ai_health_ecc_uncorrected_7d 1'
check 'ai_health_mce_7d 1'
check 'ai_health_chat_backup_last_success_timestamp_seconds 1700000000'
BACKUP_STATE="$d/none" OUT="$d/out2.prom" RAS_DB="$db" PATH="$d/bin:$PATH" bash "$here/ai-health.sh"
grep -qxF 'ai_health_chat_backup_last_success_timestamp_seconds 0' "$d/out2.prom" && echo 'ok   missing backup state exports 0' || { echo 'FAIL missing state'; fail=1; }
grep -q '^ai_health_updated_timestamp_seconds [0-9]' "$d/out.prom" || { echo "FAIL no timestamp"; fail=1; }
[ $fail = 0 ] && echo "all ok" || { echo FAILED; exit 1; }
