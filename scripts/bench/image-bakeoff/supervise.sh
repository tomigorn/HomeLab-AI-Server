#!/usr/bin/env bash
# Every 5 s during the bake-off: GPU power, temperature, clocks, memory, load, and the rasdaemon error count (owner 2026-12-17, after the crash under image load).
# ai-server: bash supervise.sh <csv>   (stop with kill; wall power afterwards on fastpi: scripts/power-window.sh <start> <end>)
set -u
out=${1:?usage: supervise.sh <csv>}
echo "utc,power_w,limit_w,temp_c,sm_mhz,mem_mhz,vram_mib,util_pct,ras_errors" >"$out"
while true; do
  g=$(nvidia-smi --query-gpu=power.draw,power.limit,temperature.gpu,clocks.sm,clocks.mem,memory.used,utilization.gpu --format=csv,noheader,nounits | tr -d ' ')
  r=$(sudo ras-mc-ctl --errors 2>/dev/null | grep -c '^[0-9]')
  echo "$(date -u +%FT%TZ),$g,$r" >>"$out"
  sleep 5
done
