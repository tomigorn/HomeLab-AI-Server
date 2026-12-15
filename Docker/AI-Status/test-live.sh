#!/usr/bin/env bash
# Live test of the usage status (spec docs/specs/ai-usage-status.md, item 6). Run on ai-server: bash Docker/AI-Status/test-live.sh [bench|full]
#   bench  read-only: with /etc/ai-status/benchmark set and llama busy the status must be "benchmark"; numbers vs nvidia-smi, free, llama /metrics; privacy
#   full   after the benchmarks only: idle -> free, one request -> 1 running, a second -> 1 waiting, then free again (sends 2 small chat requests to the loaded chat model)
set -uo pipefail
mode=${1:-full}
here="$(dirname "$(readlink -f "$0")")"
key=$(head -1 "$here/../Llama-Cpp/secrets/api-keys")
LLAMA=http://127.0.0.1:8080
MARK="PRIVACY-MARK-$$-do-not-echo"
fail=0
ok() { echo "ok    $1"; }
bad() { echo "FAIL  $1"; fail=1; }
status() { sudo -n docker exec tls-proxy wget -q -T 5 -O - http://172.30.10.13:8090/ai-status; }
field() { python3 -c "import json,sys;d=json.loads(sys.argv[1]);v=d
for k in sys.argv[2].split('.'): v=v.get(k) if isinstance(v,dict) else None
print(v)" "$1" "$2"; }
within() { python3 -c "import sys;a,b,p=map(float,sys.argv[1:]);sys.exit(0 if abs(a-b)<=max(abs(b)*p/100,0.15) else 1)" "$1" "$2" "$3"; }
wait_for() { # <seconds> <python condition on the status d>
  local s=
  for _ in $(seq "$1"); do s=$(status) && python3 -c "import json,sys;d=json.loads(sys.argv[1]);sys.exit(0 if ($2) else 1)" "$s" && { echo "$s"; return 0; }; sleep 1; done; echo "$s"; return 1
}

numbers() {
  local s=$1
  read -r util used <<<"$(nvidia-smi --query-gpu=utilization.gpu,memory.used --format=csv,noheader,nounits | tr -d ',')"
  within "$(field "$s" gpu.vram_used_gib)" "$(python3 -c "print($used/1024)")" 5 && ok "VRAM $(field "$s" gpu.vram_used_gib) GB vs nvidia-smi $used MiB" || bad "VRAM $(field "$s" gpu.vram_used_gib) vs nvidia-smi $used MiB"
  within "$(field "$s" gpu.load_pct)" "$util" 30 && ok "GPU load $(field "$s" gpu.load_pct) % vs nvidia-smi $util % (sampled at different instants)" || bad "GPU load $(field "$s" gpu.load_pct) vs $util"
  local avail total
  read -r total avail <<<"$(awk '/MemTotal/{t=$2}/MemAvailable/{a=$2}END{print t,a}' /proc/meminfo)"
  within "$(field "$s" ram.used_gib)" "$(python3 -c "print(($total-$avail)/1048576)")" 5 && ok "RAM used $(field "$s" ram.used_gib) GB vs /proc/meminfo" || bad "RAM used $(field "$s" ram.used_gib) vs meminfo"
  local m; m=$(field "$s" model_id)
  if [ "$m" != None ]; then
    local proc; proc=$(curl -s -H "Authorization: Bearer $key" "$LLAMA/metrics?model=$m&autoload=false" | awk '/^llamacpp:requests_processing/{print $2}')
    [ "$(field "$s" running)" -ge "${proc%.*}" ] 2>/dev/null && ok "running $(field "$s" running) vs llama requests_processing $proc" || bad "running $(field "$s" running) vs $proc"
  fi
}

privacy() {
  local s=$1
  case "$s" in *PRIVACY-MARK*|*'"user'*|*'"chat'*|*'"prompt'*|*'"content'*) bad "status holds user/chat/prompt data: $s";; *) ok "no user, chat or prompt data in the status";; esac
}

ask() { # background chat request with the marker in the prompt
  curl -s -o /dev/null -H "Authorization: Bearer $key" -H 'Content-Type: application/json' "$LLAMA/v1/chat/completions" \
    -d "{\"model\":\"$1\",\"max_tokens\":400,\"messages\":[{\"role\":\"user\",\"content\":\"$MARK Count from 1 to 150, one number per line.\"}],\"chat_template_kwargs\":{\"enable_thinking\":false}}" &
}

case $mode in
  bench)
    [ -e /etc/ai-status/benchmark ] || { echo "no /etc/ai-status/benchmark: nothing to check"; exit 1; }
    s=$(status) || { bad "status unreachable"; exit 1; }
    echo "$s"
    st=$(field "$s" state); r=$(field "$s" running); w=$(field "$s" waiting)
    if [ "$r" != 0 ] || [ "$w" != 0 ]; then [ "$st" = benchmark ] && ok "benchmark busy -> state benchmark (🔴)" || bad "state $st, want benchmark"
    else [ "$st" = free ] && ok "benchmark flag but llama idle -> free" || bad "state $st"; fi
    numbers "$s"; privacy "$s"
    ;;
  full)
    [ -e /etc/ai-status/benchmark ] && { echo "/etc/ai-status/benchmark is set: run this after the benchmarks (sudo rm /etc/ai-status/benchmark)"; exit 1; }
    extra=$(sudo -n docker ps --format '{{.Names}}' | grep -vxE 'llama-server|open-webui|dcgm-exporter|tls-proxy|ai-status|aider-proxy|web-vpn-.*')
    [ -n "$extra" ] && { echo "other containers run ($extra): a benchmark may still be going; stop"; exit 1; }
    s=$(wait_for 30 'd["state"]=="free"') && ok "idle -> free (🟢)" || { bad "not free when idle: $s"; exit 1; }
    m=$(field "$s" model_id); [ "$m" = None ] && m=qwen4-35b-a3b
    echo "model: $m"; numbers "$s"
    ask "$m"; sleep 1
    s=$(wait_for 30 'd["state"]=="busy" and d["running"]==1 and d["waiting"]==0') && ok "one request -> busy, 1 running, 0 waiting (🟡); wait $(field "$s" wait_s) s" || bad "one request: $s"
    privacy "$s"
    ask "$m"
    s=$(wait_for 30 'd["running"]==1 and d["waiting"]==1') && ok "second request -> 1 running, 1 waiting (🟡); wait $(field "$s" wait_s) s" || bad "second request: $s"
    numbers "$s"; privacy "$s"
    wait
    s=$(wait_for 30 'd["state"]=="free"') && ok "both done -> free" || bad "not free after: $s"
    ;;
  *) echo "usage: $0 [bench|full]"; exit 2 ;;
esac
[ $fail = 0 ] && echo "all ok" || { echo "FAILED"; exit 1; }
