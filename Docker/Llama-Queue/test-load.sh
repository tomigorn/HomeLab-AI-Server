#!/usr/bin/env bash
# Load tests for the fair queue (spec docs/specs/fair-queue.md, pass criteria). Run on ai-server when nothing else uses the AI:
#   bash Docker/Llama-Queue/test-load.sh [alternate|background|starve|image|all]   (image: GPU hand-over to ComfyUI, spec docs/specs/image-generation.md)
# Scripted clients with short prompts through the queue (127.0.0.1:8080); X-Queue-User / X-Queue-Class stand in for people and chats.
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"
key=$(head -1 "$here/../Llama-Cpp/secrets/api-keys")
Q=http://127.0.0.1:8080
MAIN=qwen4-35b-a3b
UNC=qwen4-35b-a3b-uncensored
MAX_WAIT=$(awk -F= '/^MAX_WAIT_S=/{print $2}' "$here/.env" 2>/dev/null); MAX_WAIT=${MAX_WAIT:-300}
out=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$out"' EXIT
fail=0
ok() { echo "ok    $1"; }
bad() { echo "FAIL  $1"; fail=1; }
now() { date +%s.%N; }

# ask <model> <user> <class> <max_tokens> <tag>: one streamed request; appends "tag user start first_byte end http" to $out/log
ask() {
  local t0 r
  t0=$(now)
  r=$(curl -s -o /dev/null -w '%{time_starttransfer} %{time_total} %{http_code}' -H "Authorization: Bearer $key" -H 'Content-Type: application/json' \
    -H "X-Queue-User: $2" -H "X-Queue-Class: $3" "$Q/v1/chat/completions" \
    -d "{\"model\":\"$1\",\"stream\":true,\"max_tokens\":$4,\"messages\":[{\"role\":\"user\",\"content\":\"Count from 1 to 400, one number per line.\"}],\"chat_template_kwargs\":{\"enable_thinking\":false}}")
  set -- "$5" "$2" "$t0" $r
  echo "$1 $2 $3 $(python3 -c "import sys;print(float(sys.argv[1])+float(sys.argv[2]), float(sys.argv[1])+float(sys.argv[3]))" "$3" "$4" "$5") $6" >>"$out/log"
}

# hog <model> <user> <class> <max_tokens> <seconds>: requests back to back
hog() { local end=$(( $(date +%s) + $5 )); while [ "$(date +%s)" -lt "$end" ]; do ask "$1" "$2" "$3" "$4" "hog-$2"; done; }

idle() { # wait until the queue and llama are idle
  for _ in $(seq 120); do
    p=$(curl -s -H "Authorization: Bearer $key" "$Q/metrics?model=$1&autoload=false" | awk '/^llamacpp:requests_processing/{print int($2)}')
    [ "${p:-0}" = 0 ] && return 0; sleep 1
  done; return 1
}

alternate() {
  echo "== 2 users x 5 requests alternate (3 blockers fill the slots first)"
  : >"$out/log"
  idle $MAIN
  for i in 1 2 3; do ask $MAIN blocker interactive 150 "blk$i" & done
  sleep 2
  for i in 1 2 3 4 5; do ask $MAIN alice interactive 40 "a$i" & sleep 0.05; done
  for i in 1 2 3 4 5; do ask $MAIN bob interactive 40 "b$i" & sleep 0.05; done
  wait
  python3 - "$out/log" <<'PY' && ok "alice and bob alternate" || bad "no alternation"
import sys
rows=[l.split() for l in open(sys.argv[1])]
ab=sorted((float(r[3]),r[1]) for r in rows if r[1] in("alice","bob"))
bad=[r for r in rows if r[5]!="200"]
print("start order:", " ".join(f"{u[0]}@{t-ab[0][0]:.1f}" for t,u in ab), "| http not 200:", len(bad))
# starts within 0.3 s are one admission round (slots freed together); after each round the counts differ by at most 1
a=b=0; ok=not bad; i=0
while i<len(ab):
    t=ab[i][0]
    while i<len(ab) and ab[i][0]-t<0.3:
        a+=ab[i][1]=="alice"; b+=ab[i][1]=="bob"; i+=1
    if abs(a-b)>1: ok=False
sys.exit(0 if ok and a==5 and b==5 else 1)
PY
}

background() {
  echo "== a background job never blocks a chat"
  : >"$out/log"
  idle $MAIN
  for i in 1 2 3 4 5 6; do hog $MAIN "job$i" background 300 60 & done
  sleep 15
  local peak=0 p
  for _ in 1 2 3 4 5; do
    p=$(curl -s -H "Authorization: Bearer $key" "$Q/metrics?model=$MAIN&autoload=false" | awk '/^llamacpp:requests_processing/{print int($2)}')
    [ "${p:-0}" -gt "$peak" ] && peak=$p; sleep 1
  done
  ask $MAIN carol interactive 40 chat
  wait
  python3 - "$out/log" "$peak" <<'PY' && ok "chat started at once beside a 6-stream background job" || bad "chat waited behind background work"
import sys
rows=[l.split() for l in open(sys.argv[1])]
c=[r for r in rows if r[0]=="chat"][0]
wait=float(c[3])-float(c[2])
print(f"chat first byte after {wait:.1f} s (http {c[5]}); background running at most {sys.argv[2]} (llama slots 3, one kept for chats)")
sys.exit(0 if c[5]=="200" and wait<10 and int(sys.argv[2])<=2 else 1)
PY
}

starve() {
  echo "== uncensored while main is permanently busy (max wait ${MAX_WAIT} s)"
  : >"$out/log"
  idle $MAIN
  local dur=$((MAX_WAIT + 120))
  for u in 1 2 3 4; do hog $MAIN "busy$u" interactive 200 "$dur" & done
  sleep 10
  ask $UNC dave interactive 40 unc
  python3 - "$out/log" "$MAX_WAIT" <<'PY' && ok "uncensored answered within the max wait (+ running answers + switch)" || bad "uncensored starved"
import sys
rows=[l.split() for l in open(sys.argv[1])]
u=[r for r in rows if r[0]=="unc"][0]
mx=float(sys.argv[2]); t0=float(u[2])
first=float(u[3])-t0; total=float(u[4])-t0
main_after=[r for r in rows if r[0].startswith("hog") and float(r[3])>t0]
print(f"uncensored: first byte after {first:.0f} s, done after {total:.0f} s (http {u[5]}); main requests started meanwhile: {len(main_after)}")
# admission at the max wait, then the running main answers (200 tokens, < 15 s) and the switch (~20 s) before the first byte
sys.exit(0 if u[5]=="200" and first<=mx+60 else 1)
PY
  kill $(jobs -p) 2>/dev/null; wait 2>/dev/null
}

image() {
  echo "== GPU hand-over: running chat finishes, llama unloads, image, chat during the image waits; no OOM, no cut answer"
  : >"$out/log"
  local G=http://172.30.10.10:8188 wf=${IMAGE_WORKFLOW:-$here/../ComfyUI/workflows/flux2-klein-4b.generate.json} since
  since=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  idle $MAIN
  # a long answer that is running when the image job arrives; its body is kept to check it was not cut
  ( curl -s -N -H "Authorization: Bearer $key" -H 'Content-Type: application/json' -H "X-Queue-User: chat1" "$Q/v1/chat/completions" \
      -d "{\"model\":\"$MAIN\",\"stream\":true,\"max_tokens\":400,\"messages\":[{\"role\":\"user\",\"content\":\"Count from 1 to 400, one number per line.\"}],\"chat_template_kwargs\":{\"enable_thinking\":false}}" >"$out/chat1"; echo "chat1 end $(now)" >>"$out/log" ) &
  sleep 3
  local body; body=$(python3 -c "import json,sys;w=json.load(open(sys.argv[1]));w['prompt']['inputs']['text']='A small red lighthouse on a rocky coast at dusk, photo';print(json.dumps({'prompt':w,'client_id':'load-test'}))" "$wf")
  echo "image post $(now)" >>"$out/log"
  local pid; pid=$(curl -s -H "Authorization: Bearer $key" -H 'Content-Type: application/json' -H "X-Queue-User: owner" "$G/prompt" -d "$body" | python3 -c "import json,sys;print(json.load(sys.stdin).get('prompt_id',''))")
  echo "image accepted $(now) $pid" >>"$out/log"
  ask $MAIN chat2 interactive 40 chat2 &
  local peak=0 m
  for _ in $(seq 600); do
    m=$(nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits); [ "$m" -gt "$peak" ] && peak=$m
    if curl -s -H "Authorization: Bearer $key" "$G/history/$pid" | python3 -c "import json,sys;h=json.load(sys.stdin);s=h.get(sys.argv[1],{}).get('status',{});sys.exit(0 if s.get('completed') or s.get('status_str')=='error' else 1)" "$pid"; then break; fi
    sleep 0.5
  done
  echo "image done $(now) $(curl -s -H "Authorization: Bearer $key" "$G/history/$pid" | python3 -c "import json,sys;print(json.load(sys.stdin)[sys.argv[1]]['status']['status_str'])" "$pid")" >>"$out/log"
  wait
  local oom; oom=$(sudo docker logs --since "$since" llama-server 2>&1 | grep -ci 'out of memory'; sudo docker logs --since "$since" comfyui 2>&1 | grep -ci 'outofmemory\|out of memory')
  python3 - "$out/log" "$out/chat1" "$peak" "$oom" <<'PY' && ok "image waited for the running answer, chat waited for the image, no OOM" || bad "GPU hand-over"
import sys
log=[l.split() for l in open(sys.argv[1])]
ev={(r[0],r[1]):r for r in log if len(r)>2}
chat1=open(sys.argv[2]).read()
c2=[r for r in log if r[0]=="chat2"][0]
t=lambda k: float(ev[k][2])
done=t(("image","done")); status=ev[("image","done")][3] if len(ev[("image","done")])>3 else "?"
c2_first=float(c2[3]); oom=sum(int(x) for x in sys.argv[4].split())
print(f"chat1 complete: {'[DONE]' in chat1} ({chat1.count('data:')} chunks), ended {t(('chat1','end'))-t(('image','post')):+.1f} s after the image post; image {status}, done {done-t(('image','post')):.1f} s after the post; chat2 first byte {c2_first-done:+.1f} s after the image, http {c2[5]}; VRAM peak {sys.argv[3]} MiB; OOM lines {oom}")
ok = "[DONE]" in chat1 and status=="success" and c2[5]=="200" and c2_first>=done-1 and oom==0 and int(sys.argv[3])<12288
sys.exit(0 if ok else 1)
PY
}

case ${1:-all} in
  alternate) alternate ;;
  background) background ;;
  starve) starve ;;
  image) image ;;
  all) alternate; background; starve; image ;;
  *) echo "usage: $0 [alternate|background|starve|image|all]"; exit 2 ;;
esac
[ $fail = 0 ] && echo "all ok" || { echo "FAILED"; exit 1; }
