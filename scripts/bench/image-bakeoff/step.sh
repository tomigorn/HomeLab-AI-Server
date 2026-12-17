#!/usr/bin/env bash
# One supervised bake-off step on ai-server: starts ComfyUI and the 5 s logger if needed, then bakeoff.py in the background.
# ai-server: bash step.sh <sources|generate|edit> [model]
set -u
here="$(dirname "$(readlink -f "$0")")"
out=/srv/bulk/ai/image-bakeoff
mkdir -p "$out"
if [ "$(sudo docker inspect -f '{{.State.Running}}' comfyui)" != true ]; then
  sudo docker start comfyui >/dev/null
fi
for _ in $(seq 60); do [ "$(sudo docker inspect -f '{{.State.Health.Status}}' comfyui)" = healthy ] && break; sleep 5; done
echo "comfyui $(sudo docker inspect -f '{{.State.Health.Status}}' comfyui)"
pgrep -f supervise.sh >/dev/null || setsid nohup bash "$here/supervise.sh" "$out/supervise.csv" >/dev/null 2>&1 </dev/null &
log="$out/run-$1-${2:-all}.log"
echo "$1 ${2:-all} start $(date -u +%FT%TZ)" >>"$out/steps.txt"
setsid nohup python3 "$here/bakeoff.py" "$out" "$1" ${2:-} >"$log" 2>&1 </dev/null &
echo "started $1 ${2:-all}, log $log"
