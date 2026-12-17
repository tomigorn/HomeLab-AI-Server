#!/usr/bin/env bash
# Tests for ai-update.sh with fake commands (no docker, apt or reboot). fastpi: bash scripts/ai-update/test_ai-update.sh
set -uo pipefail
S=$(cd "$(dirname "$0")" && pwd)/ai-update.sh
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
pass=0 fail=0
ok() { if eval "$2"; then echo "  ok   $1"; pass=$((pass + 1)); else echo "  FAIL $1"; fail=$((fail + 1)); fi; }

mkrepo() {
  mkdir -p "$T/repo/Docker/Open-WebUI" "$T/repo/Docker/Llama-Cpp"
  echo '    image: ghcr.io/open-webui/open-webui:0.14.0@sha256:abc' > "$T/repo/Docker/Open-WebUI/docker-compose.yaml"
  echo '    image: ghcr.io/ggml-org/llama.cpp:server-cuda-v1.1.1@sha256:def' > "$T/repo/Docker/Llama-Cpp/docker-compose.yaml"
}
# run <name> [VAR=value ...]: fresh state dir, fakes that succeed unless told otherwise
run() {
  local n=$1; shift
  rm -rf "$T/$n"; mkdir -p "$T/$n"
  cat > "$T/$n/images" <<EOF
#!/bin/sh
printf 'auto_update_result{result="${IMG_RESULT:-current}"} 1\n' > "$T/$n/state/auto_update.prom"
exit ${IMG_RC:-0}
EOF
  printf '#!/bin/sh\necho Listing...\necho "nvidia-utils-595-server/resolute-updates 595.130-0 amd64 [upgradable from: 595.112-0]"\necho "bash/resolute-updates 5.3-2 amd64 [upgradable from: 5.3-1]"\n' > "$T/$n/upgradable"
  printf '#!/bin/sh\ncase $1 in open-webui/open-webui) echo v0.14.1;; *) echo v1.1.1;; esac\n' > "$T/$n/latest"
  printf '#!/bin/sh\necho rebooted > %s\n' "$T/$n/rebooted" > "$T/$n/reboot"
  chmod +x "$T/$n"/*
  env AU_REPO="$T/repo" AU_DIR="$T/$n/state" AU_KEEP="$T/$n/keep" AU_NEED_REBOOT="$T/$n/need-reboot" \
      AU_IMAGES="$T/$n/images" AU_APT_UPDATE=true AU_OS="${OS_CMD:-true}" AU_UPGRADABLE="$T/$n/upgradable" \
      AU_CHECKS="${CHECKS_CMD:-true}" AU_POLICY=true AU_REBOOT="$T/$n/reboot" AU_LATEST="$T/$n/latest" AU_BOOT_TRIES=2 AU_NAP=0 \
      "$@" bash "$S" ${MODE_ARG:-} > "$T/$n/out" 2>&1
  echo $? > "$T/$n/rc"
}
prom() { cat "$T/$1/state/ai_update.prom" 2>/dev/null; }
mkrepo

echo "== a clean run"
run clean
ok "exit 0" '[[ $(cat $T/clean/rc) == 0 ]]'
ok "all steps ok" '[[ $(prom clean | grep -c "ai_update_step_ok{step=\"[a-z]*\"} 1") == 3 ]]'
ok "Open WebUI 0.14.1 listed as one-way" 'prom clean | grep -q "kind=\"image\",item=\"Open-WebUI\",have=\"0.14.0\",want=\"0.14.1\""'
ok "llama.cpp current: not listed" '! prom clean | grep -q "item=\"Llama-Cpp\""'
ok "held NVIDIA package listed" 'prom clean | grep -q "kind=\"os\",item=\"nvidia-utils-595-server\",have=\"595.112-0\",want=\"595.130-0\""'
ok "ordinary package not listed" '! prom clean | grep -q "item=\"bash\""'
ok "keep-awake set and released" '[[ ! -e $T/clean/keep ]] && grep -q "keep-awake released" $T/clean/out'
ok "no reboot" '[[ ! -e $T/clean/rebooted ]]'

echo "== a rollback"
IMG_RESULT=rolled_back run rolled
ok "exit 1" '[[ $(cat $T/rolled/rc) == 1 ]]'
ok "images step failed" 'prom rolled | grep -q "ai_update_step_ok{step=\"images\"} 0"'
ok "rolled back counted" 'prom rolled | grep -q "ai_update_images{result=\"rolled_back\"} 1"'

echo "== failed OS step"
OS_CMD=false run osfail
ok "os step failed" 'prom osfail | grep -q "ai_update_step_ok{step=\"os\"} 0" && [[ $(cat $T/osfail/rc) == 1 ]]'

echo "== keep-awake set by someone else stays"
touch "$T/keep-other"; run kept AU_KEEP="$T/keep-other"
ok "not removed" '[[ -e $T/keep-other ]]'

echo "== reboot required, checks pass"
mkdir -p "$T/reb"; touch "$T/reb/need-reboot"
run reb2 AU_NEED_REBOOT="$T/reb/need-reboot"
ok "rebooted" '[[ -e $T/reb2/rebooted ]]'
ok "marked rebooting" 'prom reb2 | grep -q "^ai_update_rebooting 1" && [[ -e $T/reb2/state/rebooting ]]'

echo "== reboot required, checks fail"
CHECKS_CMD=false run nored AU_NEED_REBOOT="$T/reb/need-reboot"
ok "no reboot" '[[ ! -e $T/nored/rebooted ]]'
ok "reboot step failed, exit 1" 'prom nored | grep -q "ai_update_step_ok{step=\"reboot\"} 0" && [[ $(cat $T/nored/rc) == 1 ]]'

echo "== boot check"
cp -r "$T/reb2/state" "$T/bootstate"
boot() { local n=$1; shift; rm -rf "$T/$n"; mkdir -p "$T/$n"; cp -r "$T/bootstate" "$T/$n/state"
  env AU_REPO="$T/repo" AU_DIR="$T/$n/state" AU_CHECKS="${CHECKS_CMD:-true}" AU_POLICY=true AU_BOOT_TRIES=2 AU_NAP=0 bash "$S" --boot-check > "$T/$n/out" 2>&1; echo $? > "$T/$n/rc"; }
boot bootok
ok "healthy after reboot" 'prom bootok | grep -q "^ai_update_boot_healthy 1" && prom bootok | grep -q "^ai_update_rebooting 0" && [[ ! -e $T/bootok/state/rebooting ]]'
ok "run lines kept" 'prom bootok | grep -q "ai_update_step_ok{step=\"images\"} 1"'
CHECKS_CMD=false boot bootbad
ok "unhealthy after reboot, exit 1" 'prom bootbad | grep -q "^ai_update_boot_healthy 0" && [[ $(cat $T/bootbad/rc) == 1 ]]'

echo "== usage"
ok "unknown option exits 2" 'bash $S --nope >/dev/null 2>&1; [[ $? == 2 ]]'
echo "ai-update: $pass passed, $fail failed"
(( fail == 0 ))
