#!/bin/bash
# runs ON ai-server under nohup + setsid: waits for "chain-f done" in chain-f.log and for no benchmark container left (checks every 60 s), then runs chain-g.sh
L=/home/ai/bench/results/chain-f.log
echo "$(date -u +%FT%TZ) waiting for chain-f done (pid $$)"
until grep -q "chain-f done" "$L" 2>/dev/null; do sleep 60; done
while sudo -n docker ps --format '{{.Names}}' | grep -qE '^(aider-bench-|chainf-|compat-|tunectx-|chaing-)'; do sleep 60; done
echo "$(date -u +%FT%TZ) chain-f done seen, starting chain-g"
bash /home/ai/bench/chain-g/chain-g.sh
echo "$(date -u +%FT%TZ) chain-g exited rc=$?"
