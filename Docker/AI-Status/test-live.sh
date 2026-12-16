#!/usr/bin/env bash
# Live test of the usage status (spec docs/specs/ai-usage-status.md, item 6). Run on ai-server: bash Docker/AI-Status/test-live.sh [bench|full]
#   bench  read-only: with /etc/ai-status/benchmark set and llama busy the status must be "benchmark"; numbers vs nvidia-smi, free, llama /metrics; privacy
#   full   after the benchmarks only: idle -> free, one request -> 1 running, one more than the slots -> 1 waiting, then free again (sends slots+1 small chat requests to the loaded chat model)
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

proc() { curl -s -H "Authorization: Bearer $key" "$LLAMA/metrics?model=$1&autoload=false" | awk '/^llamacpp:requests_processing/{print int($2)}'; }
gpu_samples() { for _ in 1 2 3 4; do nvidia-smi --query-gpu=utilization.gpu --format=csv,noheader,nounits | tr -d ' %'; sleep 0.5; done; }

numbers() {
  local s=$1 used
  used=$(nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits | tr -d ' ,')
  within "$(field "$s" gpu.vram_used_gib)" "$(python3 -c "print($used/1024)")" 5 && ok "VRAM $(field "$s" gpu.vram_used_gib) GB vs nvidia-smi $used MiB" || bad "VRAM $(field "$s" gpu.vram_used_gib) vs nvidia-smi $used MiB"
  # load is a moving value: the status number must lie within 15 points of the min..max of nvidia-smi samples taken right around a fresh status
  local smp s2 load gpid
  gpu_samples >/tmp/gpu.$$ & gpid=$!
  sleep 1; s2=$(status); wait "$gpid"
  smp=$(tr '\n' ' ' </tmp/gpu.$$); rm -f /tmp/gpu.$$
  load=$(field "$s2" gpu.load_pct)
  python3 -c "import sys;v=float(sys.argv[1]);a=[float(x) for x in sys.argv[2:]];sys.exit(0 if min(a)-15<=v<=max(a)+15 else 1)" "$load" $smp && ok "GPU load $load % vs nvidia-smi samples $smp(+-15)" || bad "GPU load $load vs nvidia-smi samples $smp"
  # independent source: free(1) -> cache = buff/cache - shared, programs = total - free - cache; within 5 % of total + 0.3 GB
  local prog
  prog=$(free -k | awk '/^Mem:/{print ($2-$4-($6-$5))/1048576}')
  python3 -c "import sys;a,b=map(float,sys.argv[1:]);sys.exit(0 if abs(a-b)<=0.3+b*0.05 else 1)" "$(field "$s" ram.programs_gib)" "$prog" && ok "RAM programs $(field "$s" ram.programs_gib) GB vs free(1) $prog" || bad "RAM programs $(field "$s" ram.programs_gib) vs free(1) $prog"
  python3 -c "import sys;r=__import__('json').loads(sys.argv[1])['ram'];t=r['programs_gib']+r['cache_gib']+r['free_gib'];sys.exit(0 if abs(t-r['total_gib'])<=1 else 1)" "$s" && ok "RAM programs+cache+free = total ($(field "$s" ram.total_gib) GB)" || bad "RAM parts do not add up to total"
  local m; m=$(field "$s" model_id)
  if [ "$m" != None ]; then
    # llama's own counter moves independently of the status snapshot: running must lie between the counter before and after
    local p1 p2 run
    p1=$(proc "$m"); s2=$(status); p2=$(proc "$m"); run=$(field "$s2" running)
    python3 -c "import sys;r,a,b=map(float,sys.argv[1:]);sys.exit(0 if min(a,b)<=r<=max(a,b) else 1)" "$run" "${p1:-0}" "${p2:-0}" && ok "running $run vs llama requests_processing $p1..$p2" || bad "running $run vs llama requests_processing $p1..$p2"
  fi
}

# strict: the marker must not appear anywhere, and every key must be on the allow-list (no user/chat/prompt/content key, at any depth); values are not matched by word
PRIVACY_PY='
import json,sys
ALLOWED={"state","running","waiting","wait_s","model","model_id","switching_to","work","benchmark_series","gpu","load_pct","vram_used_gib","vram_total_gib","cpu_pct","cpu_cores","ram","programs_gib","cache_gib","free_gib","total_gib","speed","read_tok_s","write_tok_s","updated","mine","position"}
raw,mark=sys.argv[1],sys.argv[2]
if mark in raw: sys.exit(2)
def keys(o):
    if isinstance(o,dict):
        for k,v in o.items(): yield k; yield from keys(v)
    elif isinstance(o,list):
        for v in o: yield from keys(v)
bad=[k for k in keys(json.loads(raw)) if k not in ALLOWED]
sys.exit(3 if bad else 0)'
privacy_check() { python3 -c "$PRIVACY_PY" "$1" "$MARK"; }
privacy() {
  privacy_check "$1"; case $? in
    0) ok "no user, chat or prompt data in the status (marker absent, only allow-listed keys)";;
    2) bad "prompt marker found in the status: $1";;
    *) bad "unexpected key in the status: $1";;
  esac
}
privacy_selftest() {
  privacy_check "{\"state\":\"free\",\"work\":\"chat or coding API\"}"; [ $? = 0 ] || bad "selftest: a normal value was rejected"
  privacy_check "{\"state\":\"free\",\"user\":\"x\"}"; [ $? = 3 ] || bad "selftest: a user key was not caught"
  privacy_check "{\"state\":\"$MARK\"}"; [ $? = 2 ] || bad "selftest: the marker was not caught"
}

ask() { # background chat request with the marker in the prompt
  # scripts on the host are background for the fair queue (Docker/Llama-Queue); this test stands in for chats
  curl -s -o /dev/null -H "Authorization: Bearer $key" -H 'Content-Type: application/json' -H 'X-Queue-Class: interactive' "$LLAMA/v1/chat/completions" \
    -d "{\"model\":\"$1\",\"max_tokens\":600,\"messages\":[{\"role\":\"user\",\"content\":\"$MARK Count from 1 to 150, one number per line.\"}],\"chat_template_kwargs\":{\"enable_thinking\":false}}" &
}

privacy_selftest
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
    extra=$(sudo -n docker ps --format '{{.Names}}' | grep -vxE 'llama-server|llama-queue|llama-task|open-webui|dcgm-exporter|tls-proxy|ai-status|aider-proxy|web-vpn-.*')
    [ -n "$extra" ] && { echo "other containers run ($extra): a benchmark may still be going; stop"; exit 1; }
    s=$(wait_for 30 'd["state"]=="free"') && ok "idle -> free (🟢)" || { bad "not free when idle: $s"; exit 1; }
    m=$(field "$s" model_id); [ "$m" = None ] && m=qwen4-35b-a3b
    echo "model: $m"; numbers "$s"
    ask "$m"; sleep 1
    s=$(wait_for 30 'd["state"]=="busy" and d["running"]==1 and d["waiting"]==0') && ok "one request -> busy, 1 running, 0 waiting (🟡); wait $(field "$s" wait_s) s" || bad "one request: $s"
    privacy "$s"
    slots=$(curl -s -H "Authorization: Bearer $key" "$LLAMA/slots?model=$m&autoload=false" | python3 -c "import json,sys;print(len(json.load(sys.stdin)))")
    echo "llama slots: $slots (running requests above that wait)"
    for _ in $(seq "$slots"); do ask "$m"; done
    s=$(wait_for 30 "d['running']==$slots and d['waiting']>=1") && ok "$((slots+1)) requests -> $slots running, $(field "$s" waiting) waiting (🟡); wait $(field "$s" wait_s) s" || bad "$((slots+1)) requests: $s"
    numbers "$s"; privacy "$s"
    wait
    s=$(wait_for 30 'd["state"]=="free"') && ok "both done -> free" || bad "not free after: $s"
    ;;
  *) echo "usage: $0 [bench|full]"; exit 2 ;;
esac
[ $fail = 0 ] && echo "all ok" || { echo "FAILED"; exit 1; }
