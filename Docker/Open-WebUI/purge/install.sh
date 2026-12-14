#!/usr/bin/env bash
# Installs the purge timers on ai-server: ai-purge-uncensored (daily) and ai-purge-deleted (every minute). Run on fastpi after the Deploy rsync: bash install.sh
set -euo pipefail
ssh ai-server-direct 'cd ~/HomeLab-AI-Server/Docker/Open-WebUI/purge && sudo install -m 644 ai-purge-uncensored.service ai-purge-uncensored.timer ai-purge-deleted.service ai-purge-deleted.timer /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable --now ai-purge-uncensored.timer ai-purge-deleted.timer && systemctl list-timers "ai-purge-*" --no-pager'
