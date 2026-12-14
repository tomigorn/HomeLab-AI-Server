#!/usr/bin/env bash
# Add the wall power (W, mean) of each run to a run-log CSV.
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: power-annotate.sh <runs.csv>

Reads a CSV whose header has the columns start_utc and end_utc (any order, any
other columns) and prints it to stdout with one more column, wall_w_mean, from
scripts/power-window.sh. The input file is not changed. A row without data
gets an empty value. Fields must not contain commas.

Example:
  power-annotate.sh bench-runs.csv > bench-runs-power.csv
Next: copy the numbers into docs/power-and-speed.md.
USAGE
}

case "${1:-}" in -h|--help) usage; exit 0 ;; esac
[ "$#" -eq 1 ] && [ -r "$1" ] || { usage >&2; exit 2; }

here=$(dirname "$(readlink -f "$0")")
IFS= read -r header <"$1"
header=${header%$'\r'}
IFS=, read -ra cols <<<"$header"
si=-1; ei=-1
for i in "${!cols[@]}"; do
  [ "${cols[$i]}" = start_utc ] && si=$i
  [ "${cols[$i]}" = end_utc ] && ei=$i
done
[ "$si" -ge 0 ] && [ "$ei" -ge 0 ] || { echo "header needs start_utc and end_utc" >&2; exit 2; }

echo "$header,wall_w_mean"
tail -n +2 "$1" | while IFS= read -r line; do
  line=${line%$'\r'}
  [ -n "$line" ] || continue
  IFS=, read -ra f <<<"$line"
  mean=$("$here/power-window.sh" --csv "${f[$si]}" "${f[$ei]}" | cut -d, -f1)
  echo "$line,$mean"
done
