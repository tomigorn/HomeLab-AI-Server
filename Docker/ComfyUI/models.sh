#!/usr/bin/env bash
# Downloads the image models once on the host (containers have no egress); pinned revisions, sha256 checked.
# ai-server, ~/HomeLab-AI-Server/Docker/ComfyUI: sudo bash models.sh [dest]
set -euo pipefail
DEST="${1:-/srv/models/comfyui}"
LIST="$(dirname "$0")/models.lst"
grep -v '^#' "$LIST" | while read -r repo rev path dir sha; do
  out="$DEST/$dir/$(basename "$path")"
  mkdir -p "$DEST/$dir"
  if [ -f "$out" ]; then echo "have $out"; continue; fi
  echo "get  $repo/$path"
  curl -fL --retry 5 -C - -o "$out.part" "https://huggingface.co/$repo/resolve/$rev/$path"
  if [ "$sha" != "-" ]; then
    echo "$sha  $out.part" | sha256sum -c --quiet || { echo "sha256 mismatch: $out" >&2; exit 1; }
  fi
  mv "$out.part" "$out"
done
echo "done: $(du -sh "$DEST" | cut -f1) in $DEST"
