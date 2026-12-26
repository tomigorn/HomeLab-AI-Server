#!/usr/bin/env bash
# The normal AI again after a Dory round: card free, llama-server up, flags gone. On ai-server: back.sh
sudo docker rm -f dory >/dev/null 2>&1
sudo docker start llama-server >/dev/null
sudo rm -f /etc/ai-keep-awake /etc/ai-status/benchmark
bash /home/ai/bench/aider/isolation.sh down
for _ in $(seq 60); do [ "$(sudo docker inspect -f '{{.State.Health.Status}}' llama-server)" = healthy ] && break; sleep 5; done
echo "llama-server: $(sudo docker inspect -f '{{.State.Health.Status}}' llama-server)"
sudo systemctl stop dory-back.timer 2>/dev/null
