#!/usr/bin/env bash
# Quick rollback of the fair queue (spec docs/specs/fair-queue.md), on ai-server: bash ~/HomeLab-AI-Server/Docker/Llama-Queue/rollback.sh
# Stops the queue and puts llama-server back on network "ai" at 172.30.10.10 without restarting it (the model stays loaded): Open WebUI, the TLS proxy, ai-status and the bench proxies reach llama directly again.
# Not restored: the host port 127.0.0.1:8080 (it belonged to the queue). For that and a lasting rollback: revert the Llama-Queue commits on fastpi, rsync, then `sudo docker compose up -d` in Docker/Llama-Cpp.
set -euo pipefail
sudo docker stop llama-queue
sudo docker network disconnect ai llama-queue
sudo docker network connect --ip 172.30.10.10 ai llama-server
sudo docker inspect -f '{{range $n, $c := .NetworkSettings.Networks}}{{$n}}={{$c.IPAddress}} {{end}}' llama-server
echo "rolled back: llama-server answers on 172.30.10.10:8080 again (no queue)"
