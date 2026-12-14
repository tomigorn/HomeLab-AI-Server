#!/usr/bin/env bash
# On ai-server (deploy.sh copies this folder there and runs it): sudo bash install.sh
set -euo pipefail
cd "$(dirname "$0")"
[[ -x ai-idle ]] || { echo "ai-idle binary missing: run deploy.sh on fastpi" >&2; exit 1; }
install -m 755 ai-idle /usr/local/sbin/ai-idle
[[ -e /etc/ai-idle.conf ]] || install -m 644 ai-idle.conf /etc/ai-idle.conf
install -m 644 ai-idle.service ai-idle.timer /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now ai-idle.timer
echo "installed; DRY_RUN=$(grep -oP '^DRY_RUN=\K\S+' /etc/ai-idle.conf). Next: journalctl -u ai-idle -n 5"
