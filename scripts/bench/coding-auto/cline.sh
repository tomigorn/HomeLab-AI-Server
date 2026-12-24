#!/usr/bin/env bash
# One real Cline run against coding-auto, on ai-server, in a container that reaches nothing but the model (network of the aider benchmark):
#   cline.sh <out dir> <task text>
# Copies project/ into the out dir, lets Cline work there, then runs the project's own tests.
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"
out=$(mkdir -p "$1" && readlink -f "$1"); task=$2
image=cline-bench:3.0.77
if ! sudo docker image inspect "$image" >/dev/null 2>&1; then
  printf 'FROM node:24-slim\nRUN apt-get update && apt-get install -y --no-install-recommends git ripgrep ca-certificates && npm install -g cline@3.0.77\nUSER node\nWORKDIR /work\n' | sudo docker build --network host -t "$image" - 2>&1 | tail -2
fi
bash /home/ai/bench/aider/isolation.sh up >/dev/null
cp -r "$here/project" "$out/work"; git -C "$out/work" init -q; git -C "$out/work" add -A; git -C "$out/work" -c user.name=bench -c user.email=bench@localhost commit -qm start
chmod -R a+rwX "$out/work"
K=$(head -n1 "$here/../../../Docker/Llama-Cpp/secrets/api-keys"); export K TASK="$task"
start=$(date +%s)
sudo --preserve-env=K,TASK docker run --rm --name "cline-bench-$$" --network bench-aider-int --memory 4g --pids-limit 512 --cap-drop ALL --security-opt no-new-privileges -e K -e TASK -e CLINE_TRUST_WORKSPACE=1 -v "$out/work:/work" "$image" \
  sh -c 'cline auth -p openai -k "$K" -m coding-auto -b http://aider-proxy:8080/v1 >/dev/null 2>&1; unset K; timeout 3000 cline --yolo --json -P openai -m coding-auto "$TASK"' > "$out/cline.jsonl" 2> "$out/cline.err" || echo "cline ended with $?"
echo "seconds: $(($(date +%s) - start))"
sudo docker run --rm --network none -v "$out/work:/work:ro" "$image" sh -c 'cd /work && node --test 2>&1 | tail -12'
git -C "$out/work" status --short
