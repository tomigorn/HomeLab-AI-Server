#!/usr/bin/env bash
# The preview assistant (Docker/Open-WebUI/functions/assistant_preview.py) and its trial, from fastpi:
#   run.sh route [rounds]     does the model call the picture tools by itself (no picture is made)
#   run.sh rule             the tool's own safety rule on 15 requests
#   run.sh install | share <mail address> | unshare | remove
#   run.sh browser <cases.json> <out dir>   real chats with a throwaway account (made and deleted here)
set -euo pipefail
F="$(cd "$(dirname "$(readlink -f "$0")")/../../../Docker/Open-WebUI/functions" && pwd)"
here="$(dirname "$(readlink -f "$0")")"
case "${1:-}" in browser | route | rule | install | share | unshare | remove) ;; *) sed -n 2,6p "$0" | cut -c3-; [[ ${1:-} == -h || ${1:-} == --help ]] && exit 0 || exit 2 ;; esac
if [[ $1 == browser ]]; then
  # straight to Open WebUI through a tunnel with a throwaway account: the shared SSO test account may be in use by another session
  tester() { ssh ai-server-direct "sudo docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python - $1 2>/dev/null" < "$here/tester.py"; }
  ssh -N -o ExitOnForwardFailure=yes -L 127.0.0.1:13000:127.0.0.1:3000 ai-server-direct &
  tunnel=$!
  trap 'tester off; bash "$0" unshare; kill $tunnel' EXIT
  TOKEN=$(tester on | sed -n 's/^TOKEN //p')
  export TOKEN
  bash "$0" share picture-test@example.com
  node "$here/browser.cjs" "$2" "$3"
  exit
fi
tar -cf - --owner=0 --group=0 -C "$F" chat_models.py assistant_preview.py picture.py -C "$here" route.py rule.py | ssh ai-server-direct "sudo docker exec -i open-webui sh -c 'mkdir -p /tmp/pv && tar -xf - --no-same-owner -C /tmp/pv'"
trap 'ssh ai-server-direct "sudo docker exec open-webui rm -rf /tmp/pv"' EXIT
py() { ssh ai-server-direct "sudo docker exec -w /app/backend -e PYTHONPATH=/tmp/pv:/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python -u $* 2>&1" | grep -v alembic; }
case "$1" in
  route) py /tmp/pv/route.py "${2:-1}" ;;
  rule) py /tmp/pv/rule.py ;;
  install) py /tmp/pv/assistant_preview.py install /tmp/pv/picture.py ;;
  *) py /tmp/pv/assistant_preview.py "$@" ;;
esac
