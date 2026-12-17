#!/usr/bin/env bash
# Builds ai-image-model (tests gate the build) and installs it with its bash completion.
# ai-server, ~/HomeLab-AI-Server/Docker/ComfyUI: sudo bash install-cli.sh
set -euo pipefail
cd "$(dirname "$0")"
docker build --network host -q -t ai-image-model:build ai-image-model >/dev/null
id=$(docker create ai-image-model:build /ai-image-model)
docker cp "$id:/ai-image-model" /tmp/ai-image-model
docker rm "$id" >/dev/null
install -m 0755 /tmp/ai-image-model /usr/local/bin/ai-image-model
rm /tmp/ai-image-model
install -m 0644 completions/ai-image-model.bash /etc/bash_completion.d/ai-image-model
echo "installed /usr/local/bin/ai-image-model"
echo "Next: sudo ai-image-model list"
