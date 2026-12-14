#!/usr/bin/env bash
# Wall power of ai-server (Home Assistant sensor.ai_power) over a UTC time window.
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: power-window.sh [--csv] <start_utc> <end_utc>

Time-weighted mean, min and max of sensor.ai_power (W) between two UTC times,
read from the Home Assistant recorder database (read-only, via sudo sqlite3).
Run it on the host that runs Home Assistant.

  <start_utc>, <end_utc>   anything `date -d` accepts, read as UTC, e.g. 2026-12-14T00:20:48Z
  --csv                    one line: mean_w,min_w,max_w,samples (empty fields when no data)

The Tuya plug reports only when the power changes, so the last value before the
window is carried into it and each value counts for as long as it held.

Environment:
  HA_DB      recorder database  (default $HOME/Projects/Docker/Home-Assistant/config/home-assistant_v2.db)
  HA_ENTITY  power sensor       (default sensor.ai_power)

Example:
  power-window.sh 2026-12-14T00:20:48Z 2026-12-14T00:22:59Z
Next: scripts/power-annotate.sh <runs.csv> adds this as a column to a run log.
USAGE
}

csv=0
args=()
for a in "$@"; do
  case "$a" in
    -h|--help) usage; exit 0 ;;
    --csv) csv=1 ;;
    *) args+=("$a") ;;
  esac
done
[ "${#args[@]}" -eq 2 ] || { usage >&2; exit 2; }

DB=${HA_DB:-$HOME/Projects/Docker/Home-Assistant/config/home-assistant_v2.db}
ENTITY=${HA_ENTITY:-sensor.ai_power}
case "$ENTITY" in *[!a-z0-9_.]*) echo "bad HA_ENTITY" >&2; exit 2 ;; esac

start=$(date -u -d "${args[0]}" +%s) || { echo "cannot parse start: ${args[0]}" >&2; exit 2; }
end=$(date -u -d "${args[1]}" +%s) || { echo "cannot parse end: ${args[1]}" >&2; exit 2; }
now=$(date -u +%s)
[ "$end" -le "$now" ] || end=$now
[ "$end" -gt "$start" ] || { echo "end must be after start" >&2; exit 2; }

# last state before start, plus every state inside the window
rows=$(sudo -n sqlite3 -readonly -separator ' ' "$DB" "
  select cast(last_updated_ts as integer), state from states
   where metadata_id=(select metadata_id from states_meta where entity_id='$ENTITY')
     and state glob '[0-9]*'
     and last_updated_ts >= coalesce((select max(last_updated_ts) from states
        where metadata_id=(select metadata_id from states_meta where entity_id='$ENTITY')
          and state glob '[0-9]*' and last_updated_ts <= $start), $start)
     and last_updated_ts < $end
   order by last_updated_ts;")

result=$(printf '%s\n' "$rows" | awk -v s="$start" -v e="$end" '
  BEGIN { n=0 }
  NF==2 { t[n]=$1+0; v[n]=$2+0; n++ }
  END {
    if (n==0) { print ",,,0"; exit }
    sum=0; cov=0; min=1e9; max=-1
    for (i=0;i<n;i++) {
      a=(t[i]<s)?s:t[i]; b=(i+1<n)?t[i+1]:e
      if (b>e) b=e
      if (b<=a) continue
      sum+=v[i]*(b-a); cov+=b-a
      if (v[i]<min) min=v[i]; if (v[i]>max) max=v[i]
    }
    if (cov==0) { print ",,,0"; exit }
    printf "%.1f,%.1f,%.1f,%d\n", sum/cov, min, max, n
  }')

if [ "$csv" -eq 1 ]; then
  echo "$result"
else
  IFS=, read -r mean min max n <<<"$result"
  if [ -z "$mean" ]; then echo "no samples of $ENTITY in the window" >&2; exit 1; fi
  echo "mean ${mean} W   min ${min} W   max ${max} W   (${n} samples, $(date -u -d @"$start" +%FT%TZ) .. $(date -u -d @"$end" +%FT%TZ))"
fi
