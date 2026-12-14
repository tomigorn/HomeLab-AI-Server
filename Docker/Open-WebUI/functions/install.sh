#!/usr/bin/env bash
# Installs or updates the Open WebUI functions in this folder on ai-server (active, global; keep_chat and release_chat only active, assigned to the uncensored model by assign_action.py). Run on fastpi: bash install.sh
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"
ssh ai-server-direct "cat > /tmp/owui-install.py && sudo docker cp /tmp/owui-install.py open-webui:/tmp/owui-install.py && rm /tmp/owui-install.py" < "$here/install.py"
for fid in answer_stats delete_watch keep_chat release_chat; do
    mode=''; case "$fid" in keep_chat|release_chat) mode=local;; esac
    ssh ai-server-direct "cat > /tmp/$fid.py && sudo docker cp /tmp/$fid.py open-webui:/tmp/$fid.py && rm /tmp/$fid.py" < "$here/$fid.py"
    ssh ai-server-direct "sudo docker exec -w /app/backend -e PYTHONPATH=/app/backend open-webui python /tmp/owui-install.py $fid /tmp/$fid.py $mode; sudo docker exec open-webui rm -f /tmp/$fid.py"
done
ssh ai-server-direct "cat > /tmp/assign.py && sudo docker cp /tmp/assign.py open-webui:/tmp/assign.py && rm /tmp/assign.py" < "$here/assign_action.py"
ssh ai-server-direct "sudo docker exec -w /app/backend -e PYTHONPATH=/app/backend open-webui python /tmp/assign.py qwen4-35b-a3b-uncensored keep_chat release_chat; sudo docker exec open-webui rm -f /tmp/assign.py"
ssh ai-server-direct "sudo docker exec open-webui rm -f /tmp/owui-install.py"
