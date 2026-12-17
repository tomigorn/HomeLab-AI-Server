#!/usr/bin/env bash
# On ai-server, as ai: sudo bash ~/HomeLab-AI-Server/scripts/ai-update/install.sh   (apt hold list, units, timer)
set -euo pipefail
cd "$(dirname "$0")"
install -o root -g root -m 644 52ai-update /etc/apt/apt.conf.d/52ai-update
[[ $(apt-config dump) == *'Unattended-Upgrade::Package-Blacklist:: "nvidia-"'* ]] || { echo "52ai-update not picked up by apt" >&2; exit 1; }
chmod 755 ai-update.sh
install -o root -g root -m 644 ai-update.service ai-update.timer ai-update-boot.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable ai-update-boot.service
systemctl enable --now ai-update.timer
echo "installed. Next: sudo bash scripts/ai-update/ai-update.sh --dry-run ; systemctl list-timers ai-update.timer"
