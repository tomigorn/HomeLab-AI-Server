#!/usr/bin/env bash
# End-to-end test of purge.py (7-day rule, pin, archive) and of the delete cleaner (timer ai-purge-deleted + event function delete_watch) on the live Open WebUI with a throwaway user (never loads a model). Run on fastpi: bash test.sh
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"
run() { ssh ai-server-direct "sudo docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python - $*" ; }
hits() { ssh ai-server-direct "sudo grep -rli $1 /var/lib/docker/volumes/open-webui_open-webui-data/_data --exclude='*.bak*' | wc -l" ; }
trap 'run < "$here/test_cleanup.py" | tail -1' EXIT

echo "== 7-day purge"
t=$(run < "$here/test_setup.py" | tail -1)
run < "$here/purge.py" | tail -1
run "'$t'" < "$here/test_check.py"
n=$(hits "purgemark-7f3a9c"); echo "files still holding the purge marker: $n"; [ "$n" -eq 0 ]
n=$(hits "keepmark-7f3a9c"); echo "files holding the pinned chat's marker: $n"; [ "$n" -ge 1 ]

echo "== delete by hand"
d=$(run < "$here/test_delete.py" | tail -1)
start=$(date +%s)
until [ "$(hits "delmark-7f3a9c")" -eq 0 ]; do
    [ $(( $(date +%s) - start )) -lt 150 ] || { echo "FAIL marker still on disk after 150 s"; exit 1; }
    sleep 10
done
echo "marker gone from the whole data volume after $(( $(date +%s) - start )) s"
run "'$d'" < "$here/test_check.py"
