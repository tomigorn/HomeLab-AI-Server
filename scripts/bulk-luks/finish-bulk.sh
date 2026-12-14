#!/usr/bin/env bash
# On ai-server, as root, after setup-bulk.sh formatted the WD: Clevis/Tang slot, crypttab, fstab, mount at /srv/bulk. Idempotent, never formats.
# Binding Tang needs the recovery passphrase once, as one line on stdin; later runs need nothing.
set -euo pipefail
PART=/dev/disk/by-id/ata-WDC_WD2002FAEX-007BA0_WD-WMAY00946629-part1
NAME=bulk
MNT=/srv/bulk
TANG='{"url":"http://192.168.1.2:7500","thp":"hqPbvOvSKiaLMuaDpqmJ_YP5fugwB5ifTZqu15hs-50"}'

die() { echo "STOP: $*" >&2; exit 1; }
[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"
[ "$(blkid -o value -s TYPE "$PART" 2>/dev/null)" = crypto_LUKS ] || die "$PART is not LUKS yet: run setup-bulk.sh first"
UUID=$(blkid -o value -s UUID "$PART")

if ! clevis luks list -d "$PART" | grep tang >/dev/null; then
  [ ! -t 0 ] || die "Tang slot missing: pipe the recovery passphrase on stdin once"
  clevis luks bind -k - -d "$PART" tang "$TANG"
fi
clevis luks list -d "$PART"

if ! grep -qE "^$NAME\s" /etc/crypttab; then
  cp -a /etc/crypttab /etc/crypttab.bak-bulk-luks
  printf '%s\tUUID=%s\tnone\t\tluks,discard,_netdev,nofail\n' "$NAME" "$UUID" >> /etc/crypttab
fi
grep -E "^$NAME\s" /etc/crypttab

if ! grep -q "^/dev/mapper/$NAME " /etc/fstab; then
  [ -e /etc/fstab.bak-bulk-luks ] || cp -a /etc/fstab /etc/fstab.bak-bulk-luks
  echo "/dev/mapper/$NAME $MNT ext4 defaults,noatime,nofail,_netdev,x-systemd.device-timeout=infinity 0 2" >> /etc/fstab
fi
grep "^/dev/mapper/$NAME " /etc/fstab

# upstream systemd enables this target by preset, Ubuntu does not
systemctl enable remote-cryptsetup.target
systemctl daemon-reload
mkdir -p "$MNT"
# immutable while locked: nothing can write to the root disk under /srv/bulk
mountpoint -q "$MNT" || chattr +i "$MNT"
[ -b "/dev/mapper/$NAME" ] || systemctl start "systemd-cryptsetup@$NAME.service"
mountpoint -q "$MNT" || mount "$MNT"
install -d -m 750 -o ai -g ai "$MNT/ai"
findmnt "$MNT"
cryptsetup status "$NAME" | grep -E 'type|cipher|device:|flags'
