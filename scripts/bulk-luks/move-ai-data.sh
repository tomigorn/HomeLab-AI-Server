#!/usr/bin/env bash
# On ai-server, as root, once no benchmark or replay runs: moves /home/ai/bench and /home/ai/replay into the encrypted /srv/bulk/ai and leaves symlinks, so every script keeps its paths.
# Usage: move-ai-data.sh --check   checks only;   move-ai-data.sh --move   copy, verify, symlink, delete the plaintext originals, fstrim /
set -euo pipefail
MNT=/srv/bulk
DEST=$MNT/ai
DIRS=(/home/ai/bench /home/ai/replay)

die() { echo "STOP: $*" >&2; exit 1; }
[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"
MODE=${1:-}
[ "$MODE" = --check ] || [ "$MODE" = --move ] || die "usage: move-ai-data.sh --check | --move"

[ "$(findmnt -no SOURCE "$MNT" || true)" = /dev/mapper/bulk ] || die "$MNT is not the unlocked LUKS volume"
[ "$(lsblk -no TYPE /dev/mapper/bulk | head -n1)" = crypt ] || die "/dev/mapper/bulk is not dm-crypt"
[ -d "$DEST" ] || die "$DEST missing: run finish-bulk.sh"
BUSY=$(pgrep -af '/home/ai/(bench|replay)/' | grep -v "move-ai-data" || true)
[ -z "$BUSY" ] || die "still running:
$BUSY"
RUNNING=$(docker ps -q --filter name=aider-bench)
[ -z "$RUNNING" ] || die "aider-bench container still running"
echo "ok: $MNT encrypted and mounted, no chain, run or benchmark container active"

for src in "${DIRS[@]}"; do
  dst=$DEST/$(basename "$src")
  if [ -L "$src" ]; then echo "ok: $src already -> $(readlink "$src")"; continue; fi
  [ -d "$src" ] || die "$src missing"
  [ ! -e "$dst" ] || [ -z "$(ls -A "$dst")" ] || die "$dst exists and is not empty"
  echo "plan: $src ($(du -sh "$src" | cut -f1)) -> $dst"
  [ "$MODE" = --move ] || continue
  rsync -aHAX "$src/" "$dst/"
  DIFF=$(rsync -aHAXn --checksum --itemize-changes "$src/" "$dst/")
  [ -z "$DIFF" ] || die "copy of $src differs: $DIFF"
  mv "$src" "$src.plaintext-old"
  ln -s "$dst" "$src"
  chown -h ai:ai "$src"
  rm -r --one-file-system "$src.plaintext-old"
  echo "moved: $src -> $dst"
done
[ "$MODE" = --move ] || { echo "check passed: run with --move"; exit 0; }
# deleted plaintext blocks: TRIM on the boot SSD
fstrim -v /
ls -ld "${DIRS[@]}"
