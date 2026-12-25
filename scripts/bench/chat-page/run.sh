#!/usr/bin/env bash
# Looks at the chat page with this repo's loader.js and custom.css (page.cjs), from fastpi: run.sh <picture dir> <out dir> [dom]
#   LIVE=1 run.sh …   one real chat with the served page and real painting (live.cjs, about 8 minutes)
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"
tester() { ssh ai-server-direct "sudo docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python - $1 2>/dev/null" < "$here/../picture-tool/tester.py"; }
ssh -N -o ExitOnForwardFailure=yes -L 127.0.0.1:13000:127.0.0.1:3000 ai-server-direct &
tunnel=$!
trap 'tester off; kill $tunnel' EXIT
TOKEN=$(tester on | sed -n 's/^TOKEN //p') # leak-check: ok
export TOKEN
if [[ ${LIVE:-} ]]; then node "$here/live.cjs" "$@"; else node "$here/page.cjs" "$@"; fi
