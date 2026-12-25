#!/usr/bin/env bash
# Starts the Dory server on the benchmark network and prints its address. On ai-server: serve.sh <bf16 | q8_0 | q4_k_m> <loops>
# SLOTS: requests at once (they share the context). HEAT: temperature. BUDGET: thinking tokens. CACHE: per_loop or last_loop.
set -uo pipefail
sudo docker rm -f dory >/dev/null 2>&1
sudo docker run -d --name dory --network bench-aider-int --gpus all --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges -v /srv/models/dory2.0-4b:/m:ro llama-dory:c7a2009 \
  -m "/m/dory2-$1.gguf" --alias dory2 --host 0.0.0.0 --port 8080 -ngl 999 --ctx-size 65536 --parallel "${SLOTS:-1}" --batch-size 2048 --ubatch-size 512 --cache-type-k f16 --cache-type-v f16 --flash-attn on --no-context-shift -n 16384 \
  --jinja --reasoning on --reasoning-budget "${BUDGET:--1}" --temp "${HEAT:-1.0}" --top-p 0.95 --top-k 0 --min-p 0 --repeat-penalty 1 --override-kv "dory2.num_loops=int:$2,dory2.recurrent_kv_cache_mode=str:${CACHE:-per_loop}" >/dev/null
for _ in $(seq 120); do
  [ "$(sudo docker inspect -f '{{.State.Running}}' dory)" = true ] || break
  url="http://$(sudo docker inspect -f '{{(index .NetworkSettings.Networks "bench-aider-int").IPAddress}}' dory):8080"
  curl -fs -m 3 "$url/health" >/dev/null && { echo "$url"; exit 0; }
  sleep 2
done
sudo docker logs dory 2>&1 | grep -iE "error|out of memory|failed" | tail -3 >&2; exit 1
