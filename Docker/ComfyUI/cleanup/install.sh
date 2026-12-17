#!/usr/bin/env bash
# Installs the ComfyUI cleanup timer on ai-server (every minute). Run on ai-server after the Deploy rsync: bash install.sh
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
sudo install -m 644 ai-comfy-cleanup.service ai-comfy-cleanup.timer /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now ai-comfy-cleanup.timer
systemctl list-timers ai-comfy-cleanup.timer --no-pager
