#!/usr/bin/env bash
# Proves ComfyUI has no way out (spec docs/specs/image-generation.md item 2): capture on its network's bridge while it works, plus a connect attempt from inside.
# ai-server, ~/HomeLab-AI-Server/Docker/ComfyUI: sudo bash egress-check.sh [seconds, default 120]   (make an image meanwhile)
set -uo pipefail
secs=${1:-120}
net=$(docker network inspect comfy --format '{{.Id}}' | cut -c1-12)
br="br-$net"
pcap=$(mktemp /tmp/comfy-egress.XXXXXX.pcap)
trap 'rm -f "$pcap"' EXIT
echo "capturing on $br for $secs s (ComfyUI's network 'comfy', internal)..."
# everything that is not ComfyUI <-> the queue's gate inside 172.30.12.0/24
timeout "$secs" tcpdump -i "$br" -n -w "$pcap" 'not (src net 172.30.12.0/24 and dst net 172.30.12.0/24) and not arp' 2>/dev/null
out=$(tcpdump -r "$pcap" -n 2>/dev/null | wc -l)
inside=$(docker exec comfyui python -c "
import socket
for host, port in (('1.1.1.1', 443), ('huggingface.co', 443), ('192.168.1.2', 443)):
    try:
        socket.create_connection((host, port), timeout=3); print('OPEN', host)
    except Exception as e:
        print('blocked', host, type(e).__name__)
" 2>&1)
echo "$inside"
route=$(docker exec comfyui sh -c 'cat /proc/net/route' | awk 'NR>1 && $2=="00000000"' | wc -l)
echo "packets leaving 172.30.12.0/24: $out; default routes in the container: $route"
if [ "$out" = 0 ] && [ "$route" = 0 ] && ! grep -q OPEN <<<"$inside"; then echo "PASS: no outbound"; else echo "FAIL"; exit 1; fi
