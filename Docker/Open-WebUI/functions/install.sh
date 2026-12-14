#!/usr/bin/env bash
# Installs or updates the Open WebUI functions in this folder on ai-server (active, global). Run on fastpi: bash install.sh
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"
for fid in answer_stats; do
    ssh ai-server-direct "cat > /tmp/$fid.py && sudo docker cp /tmp/$fid.py open-webui:/tmp/$fid.py && rm /tmp/$fid.py" < "$here/$fid.py"
done
ssh ai-server-direct "cat > /tmp/owui-install.py && sudo docker cp /tmp/owui-install.py open-webui:/tmp/owui-install.py && rm /tmp/owui-install.py" < "$here/install.py"
ssh ai-server-direct "sudo docker exec -w /app/backend -e PYTHONPATH=/app/backend open-webui python /tmp/owui-install.py answer_stats /tmp/answer_stats.py; sudo docker exec open-webui rm -f /tmp/owui-install.py /tmp/answer_stats.py"
