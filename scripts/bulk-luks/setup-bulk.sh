#!/usr/bin/env bash
# One-time on ai-server, as root: turns the WD Black (ext4 `bulk`, must be empty) into LUKS2 + ext4, then runs finish-bulk.sh (Clevis/Tang, crypttab, fstab, mount).
# Recovery passphrase: one line on stdin (piped from fastpi, never typed or printed). Destroys everything on the WD partition.
# Usage: setup-bulk.sh --check                      safety checks only, changes nothing
#        <passphrase on stdin> setup-bulk.sh WD-WMAY00946629   format (the drive's serial is the confirmation)
set -euo pipefail
SERIAL=WD-WMAY00946629
DISK=/dev/disk/by-id/ata-WDC_WD2002FAEX-007BA0_WD-WMAY00946629
PART=$DISK-part1
OLD_UUID=dcd4306c-0604-4542-8544-b0d3b43fe30a
NAME=bulk
MNT=/srv/bulk
DIR=$(dirname "$(readlink -f "$0")")

die() { echo "STOP: $*" >&2; exit 1; }
ok() { echo "ok: $*"; }

[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"
MODE=${1:-}
[ "$MODE" = --check ] || [ "$MODE" = "$SERIAL" ] || die "first argument must be --check or the drive serial $SERIAL"

[ -b "$DISK" ] && [ -b "$PART" ] || die "$PART not found"
DEV=$(readlink -f "$PART")
PARENT=/dev/$(lsblk -no PKNAME "$DEV")
ok "partition $PART = $DEV on $PARENT"
[ "$(lsblk -dno ROTA "$PARENT")" = 1 ] && [ "$(lsblk -dno SIZE -b "$PARENT")" = 2000398934016 ] || die "$PARENT is not the 2 TB WD hard disk"
[ "$(lsblk -no NAME "$PARENT" | wc -l)" -eq 2 ] || die "$PARENT has more than one partition"
for m in / /boot/efi /srv/models /srv/webui; do
  src=$(findmnt -no SOURCE "$m" 2>/dev/null || true)
  [ -z "$src" ] || [ "$(lsblk -no PKNAME "$src" 2>/dev/null | head -n1)" != "$(basename "$PARENT")" ] || die "$m lives on $PARENT"
done
losetup -j "$DEV" | grep -q . && die "$DEV is used by a loop device"

FSTYPE=$(blkid -o value -s TYPE "$DEV" || true)
if [ "$FSTYPE" = crypto_LUKS ]; then
  ok "already LUKS: nothing to format"
  [ "$MODE" = --check ] && exit 0
  exec bash "$DIR/finish-bulk.sh"
fi
[ "$FSTYPE" = ext4 ] && [ "$(blkid -o value -s UUID "$DEV")" = "$OLD_UUID" ] || die "expected the old ext4 $OLD_UUID, found '${FSTYPE:-nothing}'"

CHECK_DIR=$MNT
if ! findmnt -no TARGET "$DEV" | grep -qx "$MNT"; then
  findmnt -no TARGET "$DEV" | grep -q . && die "$DEV is mounted somewhere other than $MNT"
  CHECK_DIR=/run/bulk-empty-check
  mkdir -p "$CHECK_DIR"
  mount -o ro "$DEV" "$CHECK_DIR"
fi
LEFT=$(find "$CHECK_DIR" -mindepth 1 -not -path "$CHECK_DIR/lost+found" | head -n5)
USED=$(df --output=used -B1M "$CHECK_DIR" | tail -n1 | tr -d ' ')
[ "$CHECK_DIR" = "$MNT" ] || umount "$CHECK_DIR"
[ -z "$LEFT" ] || die "not empty, first entries: $LEFT"
[ "$USED" -lt 200 ] || die "filesystem reports ${USED} MiB used"
ok "filesystem empty (only lost+found, ${USED} MiB metadata)"
if mountpoint -q "$MNT"; then
  fuser -m "$MNT" >/dev/null 2>&1 && die "processes still use $MNT: fuser -vm $MNT"
  ok "$MNT mounted, no process uses it"
fi

if [ "$MODE" = --check ]; then
  echo "check passed: '<passphrase> | setup-bulk.sh $SERIAL' would wipe $DEV and create LUKS2 '$NAME'"
  exit 0
fi

[ ! -t 0 ] || die "pipe the recovery passphrase on stdin (see README Encryption, WD Black)"
IFS= read -r PASS || true
[ "${#PASS}" -ge 20 ] || die "passphrase on stdin missing or shorter than 20 characters"

echo "Wiping $DEV in 10 s (Ctrl-C to abort)"
sleep 10
mountpoint -q "$MNT" && umount "$MNT"
[ -e /etc/fstab.bak-bulk-luks ] || cp -a /etc/fstab /etc/fstab.bak-bulk-luks
sed -i -E "s|^(UUID=$OLD_UUID\s.*)$|# \1  # replaced by LUKS $NAME|" /etc/fstab
systemctl daemon-reload
wipefs -a "$DEV"
printf '%s\n' "$PASS" | cryptsetup luksFormat --batch-mode --type luks2 --cipher aes-xts-plain64 --key-size 512 --pbkdf argon2id --label "$NAME" "$DEV"
printf '%s\n' "$PASS" | cryptsetup open --allow-discards "$DEV" "$NAME"
mkfs.ext4 -q -m 0 -L bulk-data "/dev/mapper/$NAME"
ok "LUKS2 + ext4 created"
printf '%s\n' "$PASS" | exec bash "$DIR/finish-bulk.sh"
