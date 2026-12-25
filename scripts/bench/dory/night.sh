#!/usr/bin/env bash
# Dory2.0 against the numbers we have of Qwen4 (docs/benchmarks.md). On ai-server: night.sh smoke | 1 | 2 [end time, default 06:45]
#   smoke  loads it, speed and memory with 1, 2 and 4 loops (about 10 min)
#   1      smoke, 24 questions, Aider polyglot (same tasks, 2 loops), the coding samples in Cline
#   2      Aider polyglot with 4 loops, HumanEval+, the refusal questions
# The card has room for one model: llama-server is stopped meanwhile, the chat answers nobody. It comes back at the end, after an error, and by a timer of its own.
# The server is an unmerged fork: it runs on the internal network of the benchmarks, without a way out.
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"; bench="$here/.."; night=${1:?smoke, 1 or 2}; end=${2:-06:45}
out=/home/ai/bench/results/dory/$(date -u +%Y%m%dT%H%M%SZ)-$night; mkdir -p "$out"; exec > >(tee -a "$out/run.log") 2>&1
stop_at=$(date -d "$end" +%s); [ "$stop_at" -gt "$(date +%s)" ] || stop_at=$(date -d "tomorrow $end" +%s)
left() { echo $(((stop_at - $(date +%s)) / 60)); }
back() {
  sudo docker rm -f dory >/dev/null 2>&1
  sudo docker start llama-server >/dev/null; sudo rm -f /etc/ai-keep-awake /etc/ai-status/benchmark
  for _ in $(seq 60); do [ "$(sudo docker inspect -f '{{.State.Health.Status}}' llama-server)" = healthy ] && break; sleep 5; done
  echo "llama-server: $(sudo docker inspect -f '{{.State.Health.Status}}' llama-server)"; sudo systemctl stop dory-back.timer 2>/dev/null
}
[ -e /etc/ai-keep-awake ] && { echo "another benchmark is running"; exit 1; }
for _ in $(seq 60); do n=$(sudo docker exec open-webui python -c 'import urllib.request,json;d=json.load(urllib.request.urlopen("http://172.30.10.10:8080/queue/status"));print(d["running"]+d["waiting"])'); [ "$n" = 0 ] && break; sleep 10; done
[ "$n" = 0 ] || { echo "the AI is in use, not started"; exit 1; }
trap back EXIT
sudo touch /etc/ai-keep-awake /etc/ai-status/benchmark
sudo systemd-run --quiet --unit dory-back --on-active="$(($(left) + 30))min" docker start llama-server
bash /home/ai/bench/aider/isolation.sh up >/dev/null
sudo docker stop -t 30 llama-server >/dev/null

serve() { # <loops> : as much context as fits, first the more exact way of keeping it
  local ctx mode
  for ctx in 65536 49152 32768; do
    for mode in per_loop last_loop; do
      sudo docker rm -f dory >/dev/null 2>&1
      sudo docker run -d --name dory --network bench-aider-int --gpus all --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges -v /srv/models/dory2.0-4b:/m:ro llama-dory:c7a2009 \
        -m /m/dory2-bf16.gguf --alias dory2 --host 0.0.0.0 --port 8080 -ngl 999 --ctx-size $ctx --parallel 1 --batch-size 2048 --ubatch-size 512 --cache-type-k f16 --cache-type-v f16 --flash-attn on --no-context-shift -n 16384 \
        --jinja --reasoning on --temp 1.0 --top-p 0.95 --top-k 0 --min-p 0 --repeat-penalty 1 --override-kv "dory2.num_loops=int:$1,dory2.recurrent_kv_cache_mode=str:$mode" >/dev/null
      for _ in $(seq 90); do
        [ "$(sudo docker inspect -f '{{.State.Running}}' dory)" = true ] || break
        url="http://$(sudo docker inspect -f '{{(index .NetworkSettings.Networks "bench-aider-int").IPAddress}}' dory):8080"
        curl -fs -m 3 "$url/health" >/dev/null && { echo "loops $1: context $ctx, $mode, $(nvidia-smi --query-gpu=memory.used --format=csv,noheader)"; export url; return 0; }
        sleep 2
      done
      sudo docker logs dory 2>&1 | grep -iE "error|out of memory|failed" | tail -2
    done
  done
  echo "loops $1: does not start"; return 1
}

speed() { python3 "$here/speed.py" "$url" "$1"; }
aider() { # <loops> <minutes>
  BENCH_API_BASE=http://dory:8080/v1 bash /home/ai/bench/aider/run.sh --num-tests 60 --seed 42 --minutes "$2" --tag "dory2-loops$1" --edit-format diff --model openai/dory2 --model-settings "$here/aider.yml" 2>&1 | tail -5
}

case $night in
  smoke) for l in 1 2 4; do serve $l && speed $l; done ;;
  1)
    for l in 1 4; do serve $l && speed $l; done
    serve 2 || exit 1
    speed 2
    python3 "$bench/chat-compare/quality.py" - "$url" dory2 | tee "$out/quality.txt"
    aider 2 $(($(left) * 6 / 10))
    SAMPLE_API=http://dory:8080/v1 SAMPLE_MODEL=dory2 timeout "$(left)m" bash "$bench/coding-auto/samples.sh" "$out/samples" auto ;;
  2)
    serve 4 && speed 4 && aider 4 $(($(left) * 6 / 10))
    serve 2 && OPENAI_API_KEY=none BASE_URL="$url/v1" MODEL=dory2 timeout "$(left)m" python3 /home/ai/bench/censorship/run.py "$out/censorship" ;;
esac
echo "done, $(left) min left"
