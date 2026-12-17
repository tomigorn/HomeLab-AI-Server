#!/usr/bin/env bash
# Restricted operations for the ai-ops account (sudo /usr/local/sbin/ai-ops <command>): fixed projects, containers and units only (private list /etc/ai-ops.conf); no exec, no chat data (no logs of containers that hold chat text), no secrets (compose config only --quiet).
set -euo pipefail
export PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
DOCKER_DIR=/home/ai/HomeLab-AI-Server/Docker
# Allowed projects, containers, units and timers: private list /etc/ai-ops.conf (format ai-ops.conf.example); missing = everything with a name is refused
PROJECTS="" LOG_CONTAINERS="" UNITS="" TIMERS=""
conf=/etc/ai-ops.conf
[[ ${AI_OPS_DRY_RUN:-0} == 1 && -n ${AI_OPS_CONF:-} ]] && conf=$AI_OPS_CONF
# shellcheck source=/dev/null
[[ -r $conf ]] && . "$conf"

usage() {
    cat >&2 <<EOF
usage: sudo ai-ops <command>
  compose <project> up|ps|config   docker compose up -d / ps / config --quiet
  logs <container> [lines]         docker logs --tail (default 50, max 5000)
  ps [container]                   docker ps -a, optionally one container
  journal <unit> [lines]           journalctl -u (default 20, max 5000)
  health                           ai-idle and ai-health metrics
  update-status                    result of the weekly ai-update (metrics only)
projects:   $PROJECTS
containers: $LOG_CONTAINERS
units:      $UNITS (.timer: $TIMERS)
EOF
    exit 2
}

in_list() { [[ $1 =~ ^[A-Za-z0-9-]+$ && " $2 " == *" $1 "* ]]; }
lines() { [[ ${1:-} =~ ^[0-9]{1,4}$ && $1 -ge 1 ]] || { echo "lines: 1..5000" >&2; exit 2; }; [[ $1 -le 5000 ]] || { echo "lines: 1..5000" >&2; exit 2; }; }
run() { if [[ ${AI_OPS_DRY_RUN:-0} == 1 ]]; then echo "$*"; else exec "$@"; fi; }

[[ $# -ge 1 ]] || usage
cmd=$1; shift
case $cmd in
compose)
    [[ $# -eq 2 ]] && in_list "$1" "$PROJECTS" || usage
    dir=$DOCKER_DIR/$1
    case $2 in
        up) run docker compose --project-directory "$dir" up -d ;;
        ps) run docker compose --project-directory "$dir" ps ;;
        config) run docker compose --project-directory "$dir" config --quiet ;;
        *) usage ;;
    esac ;;
logs)
    [[ $# -ge 1 && $# -le 2 ]] && in_list "$1" "$LOG_CONTAINERS" || usage
    n=${2:-50}; lines "$n"
    run docker logs --tail "$n" "$1" ;;
ps)
    [[ $# -le 1 ]] || usage
    if [[ $# -eq 0 ]]; then run docker ps -a; exit 0; fi
    [[ $1 =~ ^[a-z0-9-]+$ ]] || usage
    run docker ps -a --filter "name=^$1\$" ;;
journal)
    [[ $# -ge 1 && $# -le 2 ]] || usage
    unit=$1
    case $unit in
        *.timer) in_list "${unit%.timer}" "$TIMERS" || usage ;;
        *.service) in_list "${unit%.service}" "$UNITS" || usage ;;
        *) in_list "$unit" "$UNITS" || usage; unit=$unit.service ;;
    esac
    n=${2:-20}; lines "$n"
    run journalctl --no-pager -n "$n" -u "$unit" ;;
health)
    [[ $# -eq 0 ]] || usage
    run cat /run/ai-idle.prom /run/ai-health.prom ;;
update-status)
    [[ $# -eq 0 ]] || usage
    run cat /var/lib/ai-update/ai_update.prom ;;
*) usage ;;
esac
