#!/usr/bin/env bash
# Owner-only check as the canary (canary.cjs): enable it with only ai-users, run, then always strip and disable it again. Serialised with the other canary users by the shared lock.
# fastpi, ~/HomeLab-AI-Server: bash Docker/ComfyUI/browser-test/canary.sh [shots-dir]
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"
A=/home/pi/Projects/Docker/Authentik/scripts
exec 9>"${XDG_RUNTIME_DIR:-/tmp}/shot-canary.lock"
flock -w 600 9 || { echo "canary busy (lock)"; exit 1; }
trap 'bash "$A/canary-groups.sh" remove ai-users >/dev/null 2>&1; bash "$A/canary-disable.sh" >/dev/null 2>&1' EXIT
bash "$A/canary-enable.sh" >/dev/null && bash "$A/canary-groups.sh" add ai-users >/dev/null || { echo "canary setup failed"; exit 1; }
node "$here/canary.cjs" "${1:-/home/pi/.cache/claude-work/image-gen/shots}"
