#!/usr/bin/env bash
# Installs the daily purge timer on ai-server. Run on fastpi after the Deploy rsync: bash install.sh
set -euo pipefail
ssh ai-server-direct 'cd ~/HomeLab-AI-Server/Docker/Open-WebUI/purge && sudo install -m 644 ai-purge-uncensored.service ai-purge-uncensored.timer /etc/systemd/system/ && sudo systemctl daemon-reload && sudo systemctl enable --now ai-purge-uncensored.timer && systemctl list-timers ai-purge-uncensored.timer --no-pager'
