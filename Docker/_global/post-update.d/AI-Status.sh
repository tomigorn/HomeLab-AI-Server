# AI-Status customizations (Docker/CUSTOMIZATIONS.md "AI-Status"): the usage pill's and the idle watcher's status source.
if want ai-status; then
  check ai-status.state '^\{"state":"' "$(curl -s -m 5 http://172.30.10.13:8090/ai-status | head -c 40)"
  check ai-status.activity '^\{' "$(curl -s -m 5 http://172.30.10.13:8090/activity | head -c 1)"
  check ai-status.no-host-port '^none$' "$(p=$(docker port ai-status); echo "${p:-none}")"
fi
