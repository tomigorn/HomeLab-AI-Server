#!/usr/bin/env bash
# ai-server, ~/HomeLab-AI-Server/Docker/ComfyUI/warm: sudo bash install.sh
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
install -m 0755 ai-picture-warm /usr/local/bin/ai-picture-warm
install -m 0644 ai-picture-warm.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable ai-picture-warm.service
