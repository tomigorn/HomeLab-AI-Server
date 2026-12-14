#!/usr/bin/env bash
# One-time on ai-server, as root: discards end-to-end, so blocks freed inside the volume (deleted chats, VACUUM tails, WAL) become holes in /srv/open-webui.luks instead of old ciphertext.
# ext4 fstrim → dm-crypt (allow_discards: LUKS2 header flag + crypttab `discard`) → loop device (punches holes in the backing file) → ext4 on / → SSD.
# Trade-off (accepted, cryptsetup FAQ 5.19): an attacker with the disk sees which blocks are free, not their content.
# Idempotent; the live refresh unlocks with the Clevis/Tang slot, the key is piped and never printed.
set -euo pipefail
[ -e /etc/crypttab.bak-2026-12-14-discard ] || cp -a /etc/crypttab /etc/crypttab.bak-2026-12-14-discard
grep -qE '^open-webui\s.*\bdiscard\b' /etc/crypttab || sed -i -E 's/^(open-webui\s.*luks)(,|\s|$)/\1,discard\2/' /etc/crypttab
grep -E '^open-webui\s' /etc/crypttab
if ! cryptsetup status open-webui | grep -q discards; then
  clevis luks pass -d /srv/open-webui.luks -s 1 | cryptsetup refresh --allow-discards --persistent --key-file - open-webui
fi
cryptsetup status open-webui | grep -E 'flags|type'
cryptsetup luksDump /srv/open-webui.luks | grep -E '^Flags'
cat /sys/block/"$(basename "$(cryptsetup status open-webui | awk '/device:/ {print $2}')")"/queue/discard_max_bytes
fstrim -v /srv/webui
