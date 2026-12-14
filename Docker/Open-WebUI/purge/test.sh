#!/usr/bin/env bash
# End-to-end test of purge.py on the live Open WebUI with a throwaway user (never loads a model). Run on fastpi: bash test.sh
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"
run() { ssh ai-server-direct "sudo docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python - $*" ; }
t=$(run < "$here/test_setup.py" | tail -1)
run < "$here/purge.py" | tail -1
run "'$t'" < "$here/test_check.py"
mark=$(printf 'purgemark-%s' 7f3a9c)
ssh ai-server-direct "sudo bash -c 'cd /var/lib/docker/volumes/open-webui_open-webui-data/_data && n=\$(grep -rli $mark . --exclude=\"*.bak*\" | wc -l); echo \"files still holding the marker: \$n\"; [ \$n -eq 0 ]'"
run < "$here/test_cleanup.py" | tail -1
