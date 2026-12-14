#!/usr/bin/env bash
# One-time on ai-server, as root: ext4 inside the unlocked LUKS volume, fstab entry, mount at /srv/webui, boot-start unit. Idempotent: never formats a volume that already has a filesystem.
set -euo pipefail
DIR=$(dirname "$(readlink -f "$0")")
[ -b /dev/mapper/open-webui ] || { echo "volume locked: systemctl start 'systemd-cryptsetup@open\\x2dwebui.service'" >&2; exit 1; }
blkid /dev/mapper/open-webui >/dev/null || mkfs.ext4 -L open-webui-data /dev/mapper/open-webui
mkdir -p /srv/webui
mountpoint -q /srv/webui || chattr +i /srv/webui
if ! grep -q '^/dev/mapper/open-webui ' /etc/fstab; then
  cp -a /etc/fstab /etc/fstab.bak-2026-12-14-luks
  echo '/dev/mapper/open-webui /srv/webui ext4 defaults,nofail,_netdev,x-systemd.device-timeout=infinity 0 2' >> /etc/fstab
fi
install -m 644 "$DIR/open-webui-start.service" /etc/systemd/system/
systemctl daemon-reload
mountpoint -q /srv/webui || mount /srv/webui
install -d -m 755 /srv/webui/data
systemctl enable open-webui-start.service
findmnt /srv/webui
