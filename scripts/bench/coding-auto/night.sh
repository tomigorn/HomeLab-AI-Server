#!/usr/bin/env bash
# Aider polyglot, the same subset as runs A to D (docs/benchmarks.md 3.2), with coding-auto. On ai-server: night.sh <minutes>
# Keeps the machine awake and shows the benchmark in the usage pill while it runs; both flags go away at the end, also after an error.
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"
clean() { sudo rm -f /etc/ai-status/benchmark /etc/ai-keep-awake; }
[ -e /etc/ai-keep-awake ] && { echo "/etc/ai-keep-awake is already set by somebody else"; exit 1; }
trap clean EXIT
sudo touch /etc/ai-status/benchmark /etc/ai-keep-awake
since=$(date -u +%FT%TZ)
bash /home/ai/bench/aider/run.sh --num-tests 60 --seed 42 --minutes "$1" --tag coding-auto --edit-format diff --model openai/coding-auto --model-settings "$here/aider-auto.yml"
echo "ways taken:"
sudo docker logs --since "$since" llama-queue 2>&1 | grep '^coding:' | sed 's/after [0-9]* s/after … s/' | sort | uniq -c
