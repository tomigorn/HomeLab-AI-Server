#!/usr/bin/env bash
# Installs the nightly chat backup on ai-server. Run on fastpi after the Deploy rsync: bash install.sh
set -euo pipefail
ssh ai-server-direct 'cd ~/HomeLab-AI-Server/Docker/Open-WebUI/backup && sudo install -m 755 ai-webui-backup.sh /usr/local/sbin/ai-webui-backup && sudo install -m 644 ai-webui-backup.service ai-webui-backup.timer /etc/systemd/system/ && sudo install -d -m 700 /var/lib/ai-webui-backup && sudo systemctl daemon-reload && sudo systemctl enable --now ai-webui-backup.timer && systemctl list-timers "ai-webui-backup*" --no-pager'
