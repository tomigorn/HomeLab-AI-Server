#!/usr/bin/env bash
# On ai-server (rsync'd with the repo): sudo bash scripts/health/install.sh
set -euo pipefail
cd "$(dirname "$0")"
install -m 755 ai-health.sh /usr/local/sbin/ai-health
install -m 644 ai-health.service ai-health.timer /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now ai-health.timer
echo "installed. Next: cat /run/ai-health.prom"
