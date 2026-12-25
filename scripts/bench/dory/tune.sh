#!/usr/bin/env bash
# Which settings make Dory2.0 usable on this card: 41 HumanEval+ problems per setting. On ai-server:
#   tune.sh <out dir> "<file> <loops> <thinking tokens> <temperature>" ...     e.g. "q4_k_m 2 1024 0.6"; -1 = free thinking, 0 = none
# One line per setting in result.txt; what is there already is not done again. Needs the card for itself: the caller stops llama-server and starts it again.
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"; mkdir -p "$1"; out=$(readlink -f "$1"); shift
box() { sudo docker run --rm --network none --user 1000:1000 --tmpfs /tmp:rw,size=512m --cap-drop ALL --security-opt no-new-privileges --cpus 8 --memory 8g --pids-limit 512 -e HOME=/tmp -v "$out:$out" -v "$here/grade.py:/grade.py:ro" bench-evalplus:0.3.1 "$@"; }
[ -s "$out/problems.json" ] || box python /grade.py problems > "$out/problems.json"
now=""
for s in "$@"; do
  read -r file loops budget heat <<<"$s"; d="$out/$file-l$loops-b$budget-t$heat"; [ -s "$d/line.txt" ] && continue
  mkdir -p "$d"
  if [ "$now" != "$file $loops" ]; then
    url=$(SLOTS=4 bash "$here/serve.sh" "$file" "$loops") || { echo "$s: does not start" | tee -a "$out/result.txt"; now=""; continue; }
    now="$file $loops"
    python3 "$here/speed.py" "$url" "$loops" | sed "s/^/$file /" | tee -a "$out/speed.txt"
  fi
  python3 "$here/code.py" "$url" "$d" "$out/problems.json" "$budget" "$heat"
  box python /grade.py pad "$d" && box evalplus.evaluate --dataset humaneval --samples "$d/samples.jsonl" --parallel 8 > "$d/eval.log" 2>&1
  { printf '%-24s ' "$s"; box python /grade.py sum "$d"; } | tee "$d/line.txt" | tee -a "$out/result.txt"
done
