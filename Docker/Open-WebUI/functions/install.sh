#!/usr/bin/env bash
# Installs or updates the Open WebUI functions in this folder on ai-server (active, global; keep_chat and release_chat only active, assigned to the uncensored model by assign_action.py), the web_search tool (every user may use it) and native function calling with only that tool for both models and the model defaults (web_search_models.py). Run on fastpi: bash install.sh
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"
ssh ai-server-direct "cat > /tmp/owui-install.py && sudo docker cp /tmp/owui-install.py open-webui:/tmp/owui-install.py && rm /tmp/owui-install.py" < "$here/install.py"
for fid in answer_stats delete_watch keep_chat release_chat web_search_guide web_search; do
    mode=''; case "$fid" in keep_chat|release_chat) mode=local;; web_search) mode=tool;; esac
    ssh ai-server-direct "cat > /tmp/$fid.py && sudo docker cp /tmp/$fid.py open-webui:/tmp/$fid.py && rm /tmp/$fid.py" < "$here/$fid.py"
    ssh ai-server-direct "sudo docker exec -w /app/backend -e PYTHONPATH=/app/backend open-webui python /tmp/owui-install.py $fid /tmp/$fid.py $mode; sudo docker exec open-webui rm -f /tmp/$fid.py"
done
ssh ai-server-direct "cat > /tmp/assign.py && sudo docker cp /tmp/assign.py open-webui:/tmp/assign.py && rm /tmp/assign.py" < "$here/assign_action.py"
ssh ai-server-direct "sudo docker exec -w /app/backend -e PYTHONPATH=/app/backend open-webui python /tmp/assign.py qwen4-35b-a3b-uncensored keep_chat release_chat; sudo docker exec open-webui rm -f /tmp/assign.py"
ssh ai-server-direct "cat > /tmp/wsm.py && sudo docker cp /tmp/wsm.py open-webui:/tmp/wsm.py && rm /tmp/wsm.py" < "$here/web_search_models.py"
ssh ai-server-direct "sudo docker exec -w /app/backend -e PYTHONPATH=/app/backend open-webui python /tmp/wsm.py qwen4-35b-a3b qwen4-35b-a3b-uncensored; sudo docker exec open-webui rm -f /tmp/wsm.py"
ssh ai-server-direct "sudo docker exec open-webui rm -f /tmp/owui-install.py"
