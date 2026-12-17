#!/usr/bin/env bash
# fastpi or ai-server: bash scripts/ai-ops/test_ai-ops.sh (dry run, nothing is executed; sample lists ai-ops.conf.example)
set -u
cd "$(dirname "$0")"
export AI_OPS_DRY_RUN=1 AI_OPS_CONF=ai-ops.conf.example
fails=0
ok()  { echo "ok   $1"; }
bad() { echo "FAIL $1${2:+: $2}"; fails=$((fails + 1)); }

runs()   { out=$(bash ./ai-ops.sh "${@:2}" 2>&1) && [[ $out == "$1" ]] && ok "${*:2}" || bad "${*:2}" "$out"; }
denied() { bash ./ai-ops.sh "$@" >/dev/null 2>&1 && bad "denied: $*" || ok "denied: $*"; }

D=/home/ai/HomeLab-AI-Server/Docker
runs "docker compose --project-directory $D/Example-Project ps"            compose Example-Project ps
runs "docker compose --project-directory $D/Example-Project up -d"         compose Example-Project up
runs "docker compose --project-directory $D/Example-Project config --quiet" compose Example-Project config
runs "docker logs --tail 50 example-container"                             logs example-container
runs "docker logs --tail 200 example-container"                            logs example-container 200
runs "docker ps -a" ps
runs "docker ps -a --filter name=^example-container\$"                     ps example-container
runs "journalctl --no-pager -n 20 -u example-unit.service"                 journal example-unit
runs "journalctl --no-pager -n 5 -u example-unit.timer"                    journal example-unit.timer 5
runs "cat /run/ai-idle.prom /run/ai-health.prom"                           health
runs "cat /var/lib/ai-update/ai_update.prom"                              update-status
denied update-status x

denied compose ../../etc ps
denied compose Example-Project exec
denied compose Example-Project down
denied compose Example-Project up --build
denied compose Other-Project ps
denied logs other-container
denied logs example-container -f
denied logs example-container 1e9
denied logs example-container 100000
denied journal docker
denied journal example-unit -f
denied journal "example-unit -u docker"
denied journal "example-unit example-unit"
denied compose "Example-Project Example-Project" ps
denied logs "example-container example-container"
denied ps "x --format {{json .}}"
denied exec example-container
denied
AI_OPS_CONF=/nonexistent denied compose Example-Project ps

[[ $fails -eq 0 ]] && echo "all passed" || { echo "$fails failed"; exit 1; }
