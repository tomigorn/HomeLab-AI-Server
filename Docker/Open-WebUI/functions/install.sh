#!/usr/bin/env bash
# Installs or updates the Open WebUI functions in this folder on ai-server (filters active and global; keep_chat and release_chat only active, assigned to the uncensored model by assign_action.py), the tools web_search, read_link and everyday (every user may use them), and the chat setup (chat_models.py: skills, short thinking, presets Qwen4 Deep and Qwen4 Code, defaults for future models). Run on fastpi: bash install.sh
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"
# the container's root is read-only: files go to its /tmp (tmpfs) through docker exec, not docker cp
put() { ssh ai-server-direct "sudo docker exec -i open-webui sh -c 'cat > /tmp/$2'" < "$1"; }
run() { ssh ai-server-direct "sudo docker exec -w /app/backend -e PYTHONPATH=/app/backend open-webui python $*"; }
put "$here/install.py" owui-install.py
for fid in answer_stats delete_watch keep_chat release_chat web_search_guide code_hint tool_privacy web_search read_link everyday; do
    mode=''; case "$fid" in keep_chat|release_chat) mode=local;; web_search|read_link|everyday) mode=tool;; esac
    put "$here/$fid.py" "$fid.py"
    run "/tmp/owui-install.py $fid /tmp/$fid.py $mode"
    ssh ai-server-direct "sudo docker exec open-webui rm -f /tmp/$fid.py"
done
put "$here/assign_action.py" assign.py
run "/tmp/assign.py qwen4-35b-a3b-uncensored keep_chat release_chat"
put "$here/chat_models.py" chat_models.py
tar -C "$here/skills" --owner=0 --group=0 -cf - . | ssh ai-server-direct "sudo docker exec -i open-webui sh -c 'mkdir -p /tmp/skills && tar -xf - --no-same-owner -C /tmp/skills'"
run "/tmp/chat_models.py /tmp/skills"
ssh ai-server-direct "sudo docker exec open-webui rm -rf /tmp/owui-install.py /tmp/assign.py /tmp/chat_models.py /tmp/skills"
