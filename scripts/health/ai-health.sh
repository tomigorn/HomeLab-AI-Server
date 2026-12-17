#!/usr/bin/env bash
# ai-server health for Prometheus: writes /run/ai-health.prom (fastpi pulls it together with ai-idle's file). Counts and states only, no chat data. Run as root every minute (ai-health.timer).
set -u
OUT=${OUT:-/run/ai-health.prom}
RAS_DB=${RAS_DB:-/var/lib/rasdaemon/ras-mc_event.db}
BACKUP_STATE=${BACKUP_STATE:-/var/lib/ai-webui-backup/last-success}
tmp=$(mktemp "$OUT.XXXXXX") || exit 1
{
    echo "ai_health_updated_timestamp_seconds $(date +%s)"
    for c in open-webui llama-queue; do
        s=$(docker inspect -f '{{.State.Running}} {{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}' "$c" 2>/dev/null)
        [[ $s == "true healthy" || $s == "true none" ]] && up=1 || up=0
        echo "ai_health_container_up{name=\"$c\"} $up"
    done
    for m in /srv/webui /srv/bulk; do
        mountpoint -q "$m" && up=1 || up=0
        echo "ai_health_mounted{path=\"$m\"} $up"
    done
    # last successful chat backup (unix time, 0 = never or unreadable)
    bt=$(cat "$BACKUP_STATE" 2>/dev/null); [[ $bt =~ ^[0-9]+$ ]] || bt=0
    echo "ai_health_chat_backup_last_success_timestamp_seconds $bt"
    q() { sqlite3 -readonly "$RAS_DB" "$1" 2>/dev/null; }
    ce=$(q "select coalesce(sum(err_count),0) from mc_event where err_type='Corrected' and datetime(substr(timestamp,1,19))>datetime('now','-1 day')")
    ue=$(q "select coalesce(sum(err_count),0) from mc_event where err_type!='Corrected' and datetime(substr(timestamp,1,19))>datetime('now','-7 day')")
    # only machine checks with the UC bit (61) set; corrected patrol-scrub/read errors are logged as MCE records too
    mce=$(q "select count(*) from mce_record where (status & 2305843009213693952) != 0 and datetime(substr(timestamp,1,19))>datetime('now','-7 day')")
    if [[ $ce =~ ^[0-9]+$ && $ue =~ ^[0-9]+$ && $mce =~ ^[0-9]+$ ]]; then
        echo "ai_health_ecc_corrected_24h $ce"
        echo "ai_health_ecc_uncorrected_7d $ue"
        echo "ai_health_mce_7d $mce"
    fi
} > "$tmp" && chmod 0644 "$tmp" && mv "$tmp" "$OUT" || rm -f "$tmp"
