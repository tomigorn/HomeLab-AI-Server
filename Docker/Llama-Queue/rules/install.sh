#!/usr/bin/env bash
# ai-server, ~/HomeLab-AI-Server/Docker/Llama-Queue/rules: sudo bash install.sh
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
install -m 0644 ai-rules.tmpfiles.conf /etc/tmpfiles.d/ai-rules.conf
mountpoint -q /run/llama-queue/live || systemd-tmpfiles --create /etc/tmpfiles.d/ai-rules.conf
install -m 0755 ai-rules-backup /usr/local/sbin/ai-rules-backup
install -m 0755 ai-rules-check /usr/local/bin/ai-rules-check
install -m 0644 'run-llama\x2dqueue-live.mount' ai-rules-backup.service ai-rules-backup.timer /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now 'run-llama\x2dqueue-live.mount' ai-rules-backup.timer
