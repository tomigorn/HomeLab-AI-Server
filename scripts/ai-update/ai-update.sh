#!/usr/bin/env bash
# Weekly update of ai-server (ai-update.timer, root): image digests per project with checks and rollback (Docker/_global/scripts/auto_update.py, same file as fastpi's), then OS packages (unattended-upgrade; NVIDIA, kernel and Docker engine held by 52ai-update), one-way updates listed, reboot only when required and every check passes.
# fastpi wakes ai-server for it and reads the result (`sudo ai-ops update-status`). README "Updates", spec docs/specs/same-setup-as-fastpi.md.
set -uo pipefail

usage() {
  cat <<'EOF'
Usage: ai-update.sh                run the weekly update (ai-update.service)
       ai-update.sh --dry-run      only look: auto_update --dry-run, upgradable packages, one-way list; changes and writes nothing
       ai-update.sh --boot-check   after an update reboot (ai-update-boot.service): wait for the stack, run every check, record the result
       ai-update.sh --release      remove /etc/ai-keep-awake if this script set it (ExecStopPost)
Files: /var/lib/ai-update/ai_update.prom (result), /var/lib/ai-update/run.log (last run)
Next: sudo ai-ops update-status (as ai-ops) ; journalctl -u ai-update -n 50
EOF
}
MODE=run
case "${1:-}" in
  -h|--help) usage; exit 0 ;;
  --dry-run) MODE=dry ;;
  --boot-check) MODE=boot ;;
  --release) MODE=release ;;
  "") ;;
  *) usage >&2; exit 2 ;;
esac

REPO=${AU_REPO:-/home/ai/HomeLab-AI-Server}
DIR=${AU_DIR:-/var/lib/ai-update}
KEEP=${AU_KEEP:-/etc/ai-keep-awake}
NEED_REBOOT=${AU_NEED_REBOOT:-/var/run/reboot-required}
G=$REPO/Docker/_global/scripts
IMAGES=${AU_IMAGES:-env AUTO_UPDATE_HOST=ai-server AUTO_UPDATE_STATE=$DIR/auto-update AUTO_UPDATE_TEXTFILE=$DIR CUP_REFRESH_URL= python3 $G/auto_update.py}
OS=${AU_OS:-unattended-upgrade}
APT_UPDATE=${AU_APT_UPDATE:-apt-get update -qq}
UPGRADABLE=${AU_UPGRADABLE:-apt list --upgradable}
CHECKS=${AU_CHECKS:-bash $G/post-update-check.sh all}
POLICY=${AU_POLICY:-python3 $G/policy_check.py}
REBOOT=${AU_REBOOT:-systemctl reboot}
LATEST=${AU_LATEST:-latest_release}
HELD=${AU_HELD:-^(nvidia-|libnvidia-|linux-|docker-|containerd)}
BOOT_TRIES=${AU_BOOT_TRIES:-10}
NAP=${AU_NAP:-30}
PROM=$DIR/ai_update.prom

log() { echo "$(date '+%F %T') $*"; }
esc() { local v=${1//\\/\\\\}; v=${v//\"/\\\"}; printf '%s' "$v"; }
mkdir -p "$DIR"

release() {
  [[ -e $DIR/inhibit-owned ]] || return 0
  rm -f "$KEEP" "$DIR/inhibit-owned" && log "keep-awake released"
}
[[ $MODE == release ]] && { release; exit 0; }

# One-way updates (never automatic): newer upstream releases of the digest-pinned one-way images
ONE_WAY="Open-WebUI open-webui open-webui/open-webui
Llama-Cpp llama-server ggml-org/llama.cpp"
latest_release() { curl -fsS -m 15 "https://api.github.com/repos/$1/releases/latest" | python3 -c 'import json,sys; print(json.load(sys.stdin)["tag_name"])'; }
pending() { # lines: kind|item|have|want
  local p svc gh ref have want
  while read -r p svc gh; do
    ref=$(grep -m1 -E '^\s*image:' -A0 "$REPO/Docker/$p/docker-compose.yaml" | sed 's/.*image: *//; s/@.*//; s/ .*//')
    have=${ref##*:}; have=${have##*-v}; have=${have#v}
    want=$($LATEST "$gh" 2>/dev/null) || { echo "image|$p|$have|unknown (release lookup failed)"; continue; }
    [[ ${want#v} == "$have" ]] || echo "image|$p|$have|${want#v}"
  done <<<"$ONE_WAY"
  $UPGRADABLE 2>/dev/null | sed -n 's|^\([^/]*\)/[^ ]* \([^ ]*\) [^ ]* \[upgradable from: \([^]]*\)\]|\1 \3 \2|p' | while read -r name from to; do
    [[ $name =~ $HELD ]] && echo "os|$name|$from|$to"
  done
}

results() { # counts from auto_update.prom: rolled_back failed updated
  local f=$DIR/auto_update.prom
  echo "$(grep -c 'result="rolled_back"' "$f" 2>/dev/null) $(grep -cE 'result="(rollback_failed|error)"' "$f" 2>/dev/null) $(grep -cE 'result="(updated|recreated)"' "$f" 2>/dev/null)"
}

write_prom() { # write_prom <rebooting 0|1>
  local tmp k rb fl up
  read -r rb fl up < <(results)
  tmp=$(mktemp "$PROM.XXXXXX") || return 1
  {
    echo '# TYPE ai_update_last_run_timestamp_seconds gauge'; echo "ai_update_last_run_timestamp_seconds $START"
    echo '# TYPE ai_update_finished_timestamp_seconds gauge'; echo "ai_update_finished_timestamp_seconds $(date +%s)"
    echo '# TYPE ai_update_rebooting gauge'; echo "ai_update_rebooting $1"
    echo '# TYPE ai_update_step_ok gauge'
    for k in images os reboot; do echo "ai_update_step_ok{step=\"$k\"} ${step[$k]}"; done
    echo '# TYPE ai_update_images gauge'
    echo "ai_update_images{result=\"rolled_back\"} ${rb:-0}"; echo "ai_update_images{result=\"failed\"} ${fl:-0}"; echo "ai_update_images{result=\"updated\"} ${up:-0}"
    echo '# TYPE ai_update_pending gauge'
    while IFS='|' read -r kind item have want; do
      [[ -n $kind ]] && echo "ai_update_pending{kind=\"$(esc "$kind")\",item=\"$(esc "$item")\",have=\"$(esc "$have")\",want=\"$(esc "$want")\"} 1"
    done <<<"$PENDING"
  } > "$tmp"
  chmod 0644 "$tmp"; mv "$tmp" "$PROM"
}

checks_pass() { $CHECKS > "$DIR/checks.log" 2>&1 && $POLICY >> "$DIR/checks.log" 2>&1; }

if [[ $MODE == boot ]]; then
  [[ -e $DIR/rebooting ]] || { log "no update reboot pending: nothing to check"; exit 0; }
  ok=0
  for ((i = 1; i <= BOOT_TRIES; i++)); do checks_pass && { ok=1; break; }; sleep "$NAP"; done
  rm -f "$DIR/rebooting"
  tmp=$(mktemp "$PROM.XXXXXX") || exit 1
  { grep -vE '^(# TYPE )?ai_update_(rebooting|boot_)' "$PROM" 2>/dev/null
    echo '# TYPE ai_update_rebooting gauge'; echo 'ai_update_rebooting 0'
    echo '# TYPE ai_update_boot_healthy gauge'; echo "ai_update_boot_healthy $ok"
    echo '# TYPE ai_update_boot_checked_timestamp_seconds gauge'; echo "ai_update_boot_checked_timestamp_seconds $(date +%s)"
  } > "$tmp"
  chmod 0644 "$tmp"; mv "$tmp" "$PROM"
  (( ok )) && log "after the reboot: every check passes" || { log "after the reboot: checks FAIL (see $DIR/checks.log)"; exit 1; }
  exit 0
fi

if [[ $MODE == dry ]]; then
  $IMAGES --dry-run
  $UPGRADABLE 2>/dev/null | tail -n +2
  PENDING=$(pending); echo "one-way (listed, never automatic):"; echo "${PENDING:-  none}"
  exit 0
fi

exec 9> "$DIR/lock"
flock -n 9 || { log "another update run is active"; exit 0; }
START=$(date +%s)
declare -A step=([images]=0 [os]=0 [reboot]=1)
if [[ ! -e $KEEP ]] && touch "$KEEP"; then echo 1 > "$DIR/inhibit-owned"; log "keep-awake set"; fi

log "images: auto_update.py"
$IMAGES; rc=$?
read -r rb fl up < <(results)
log "images: exit $rc, updated ${up:-0}, rolled back ${rb:-0}, failed ${fl:-0}"
(( rc == 0 && ${rb:-0} == 0 && ${fl:-0} == 0 )) && step[images]=1

log "os: unattended-upgrade (held: $HELD)"
if $APT_UPDATE && $OS; then step[os]=1; else log "os: FAIL"; fi
PENDING=$(pending)
[[ -n $PENDING ]] && log "one-way, listed: $(tr '\n' ' ' <<<"$PENDING")"

if [[ -e $NEED_REBOOT ]]; then
  if checks_pass; then
    log "reboot required, checks pass: rebooting"
    touch "$DIR/rebooting"; write_prom 1; release
    $REBOOT
    exit 0
  fi
  step[reboot]=0; log "reboot required, but checks FAIL: not rebooting (see $DIR/checks.log)"
fi
write_prom 0
release
(( step[images] && step[os] && step[reboot] )) && { log "done"; exit 0; }
log "FAILED: $(for k in images os reboot; do [[ ${step[$k]} == 1 ]] || printf '%s ' "$k"; done)"
exit 1
