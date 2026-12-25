#!/usr/bin/env bash
# Starts a round as soon as the image is built and nothing else of ours is on the card: when-built.sh <1|2> <hours>
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"
until sudo docker image inspect llama-dory:c7a2009 >/dev/null 2>&1; do
  pgrep -f "docker build --network host -t llama-dory" >/dev/null || sudo docker image inspect llama-dory:c7a2009 >/dev/null 2>&1 || { echo "the build has failed"; exit 1; }
  sleep 10
done
# the coding samples give way; their unfinished run is done again later
for p in $(pgrep -f "coding-auto/chain.sh") $(pgrep -f "coding-auto/samples.sh"); do kill "$p" 2>/dev/null; done
for c in $(sudo docker ps --format '{{.Names}}' | grep '^cline-sample'); do sudo docker stop -t 5 "$c" >/dev/null; done
sleep 5; sudo rm -f /etc/ai-keep-awake /etc/ai-status/benchmark
exec bash "$here/night.sh" "$1" "$(date -d "+$2 hours" +%H:%M)"
