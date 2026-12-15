#!/bin/bash
# runs ON ai-server under nohup + setsid, started by chain-g-wait.sh after "chain-f done": tuning round, then apply with automatic rollback.
# 0. router (chain F's final config): baseline probe + HumanEval+ 20 + pause repro (expected: answer cut after stop-timeout 30 s)
# 1. router stopped; chain-g.py sweep (ctx 32/48/64k per slot with lowest n-cpu-moe, MTP draft 2/3/4, mlock off/on; quality guard) + decide
# 2. apply: models.ini.g (main + uncensored, stop-timeout 600), API_PORT=127.0.0.1:8080, compose ulimits only if mlock won; router recreate
# 3. checks: health, gates (main, long, nothink alias, uncensored, back to main), VRAM, loopback-only port, TLS proxy reaches llama, mlock active,
#    router probe + HumanEval+ 20 vs baseline (>= -5 % speed, quality within 1 problem), pause repro (answer must finish); any failure -> rollback of the 3 files
# 4. Open WebUI: webui.db backup (inside LUKS), chat default thinking budget 8192 for main + uncensored, check, restore on failure
# 5. usage pill live test (benchmark flag removed first); reported, no rollback (it tests the pill, not this change)
# Results: /home/ai/bench/results/chain-g/<ts>/ (summary.txt, checks.txt, variants.json, decision.json, backups). Estimate ~3.5 h (worst ~6 h).
set -u
B=/home/ai/bench
G=$B/chain-g
L=$B/results/chain-g.log
PROJ=/home/ai/HomeLab-AI-Server/Docker/Llama-Cpp
INI=$PROJ/models.ini
ENVF=$PROJ/.env
COMPOSE=$PROJ/docker-compose.yaml
R=$B/results/chain-g/$(date -u +%Y%m%dT%H%M%SZ)
MAIN=qwen4-35b-a3b
UNC=qwen4-35b-a3b-uncensored
LIMIT=11571
BUDGET=8192
PY="python3 -I $G/chain-g.py"
OWUI="sudo docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python -"
mark() { echo "$(date -u +%FT%TZ) $*" >> $L; }
check() { echo "$1 $2 ${3:-}" >> "$R/checks.txt"; mark "check $1: $2 ${3:-}"; [ "$2" = ok ]; }
health() { for i in $(seq 1 90); do curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:8080/health | grep -q 200 && return 0; sleep 10; done; return 1; }
router_up() { sudo docker rm -f chaing-main >> $L 2>&1; sudo docker compose --project-directory "$PROJ" up -d --force-recreate llama-server >> $L 2>&1; sleep 5; health; }
vram() { nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits | head -n1; }
gate() { python3 $B/compat/gate.py "$@" >> $L 2>&1; }

mkdir -p "$R"
mark "chain-g start (results $R)"
if ! health; then mark "chain-g ABORT: router not healthy at start (chain F state?), nothing changed"; mark "chain-g done (aborted)"; exit 1; fi
cp -p "$INI" "$R/models.ini.before-g"; cp -p "$ENVF" "$R/env.before-g"; cp -p "$COMPOSE" "$R/compose.before-g"
if ! cmp -s "$INI" "$R/models.ini.before-g" || ! cmp -s "$ENVF" "$R/env.before-g" || ! cmp -s "$COMPOSE" "$R/compose.before-g"; then
  mark "chain-g ABORT: backup copies differ, nothing changed"; mark "chain-g done (aborted)"; exit 1
fi
mark "backups: $(ls -l "$R" | grep -c before-g) files in $R"
if ! $PY check --out "$R" --ini "$R/models.ini.before-g" > "$R/check.log" 2>&1; then
  mark "chain-g ABORT: dry check failed (see check.log), router untouched"; mark "chain-g done (aborted)"; exit 1
fi

# 0. baseline on the router
mark "phase baseline start"
$PY probe --out "$R" --ini "$R/models.ini.before-g" --label router-before >> "$R/phases.log" 2>&1; mark "probe router-before rc=$?"
$PY quality --out "$R" --ini "$R/models.ini.before-g" --label router-before >> "$R/phases.log" 2>&1; mark "quality router-before rc=$?"
$PY pause --out "$R" --ini "$R/models.ini.before-g" --label before >> "$R/phases.log" 2>&1; mark "pause repro before rc=$? (1 = answer cut, expected with stop-timeout 30)"
health || mark "router not healthy after baseline"

# 1. sweep
mark "router stop for chain-g sweep"
sudo docker compose --project-directory "$PROJ" stop llama-server >> $L 2>&1
sleep 5
$PY sweep --out "$R" --ini "$R/models.ini.before-g" >> "$R/phases.log" 2>&1; mark "sweep rc=$?"
sudo docker rm -f chaing-main >> $L 2>&1
$PY decide --out "$R" --ini "$R/models.ini.before-g" >> "$R/phases.log" 2>&1; drc=$?; mark "decide rc=$drc: $(cat "$R/decision.json" 2>/dev/null)"

# 2. apply
rollback() {
  mark "ROLLBACK: $1"
  sudo docker logs llama-server > "$R/router-failed.log" 2>&1
  cp -p "$R/models.ini.before-g" "$INI"; cp -p "$R/env.before-g" "$ENVF"; cp -p "$R/compose.before-g" "$COMPOSE"
  if router_up && gate $MAIN; then mark "rollback: router back on the before-g files, main gate ok"; else mark "rollback: router NOT healthy after restore, needs a look"; fi
}
APPLIED=0
if [ "$drc" = 0 ] && [ -s "$R/models.ini.g" ]; then
  cp "$R/models.ini.g" "$INI"
  sed -i 's/^API_PORT=.*/API_PORT=127.0.0.1:8080/' "$ENVF"
  [ -s "$R/compose.g" ] && cp "$R/compose.g" "$COMPOSE"
  mark "apply: models.ini.g, API_PORT=127.0.0.1:8080$([ -s "$R/compose.g" ] && echo ', compose ulimits memlock'); router recreate"
  F=""
  if ! router_up; then F="health"
  else
    gate $MAIN && check gate-main ok || { check gate-main FAIL; F="$F gate-main"; }
    gate $MAIN --long && check gate-main-long ok || { check gate-main-long FAIL; F="$F gate-main-long"; }
    gate $MAIN-nothink --nothink && check gate-nothink-alias ok || { check gate-nothink-alias FAIL; F="$F gate-nothink"; }
    v=$(vram); [ "$v" -le "$LIMIT" ] && check vram-main ok "$v MiB" || { check vram-main FAIL "$v MiB"; F="$F vram-main"; }
    gate $UNC && check gate-uncensored ok || { check gate-uncensored FAIL; F="$F gate-unc"; }
    v=$(vram); [ "$v" -le "$LIMIT" ] && check vram-uncensored ok "$v MiB" || { check vram-uncensored FAIL "$v MiB"; F="$F vram-unc"; }
    gate $MAIN && check gate-main-back ok || { check gate-main-back FAIL; F="$F gate-main-back"; }
    p=$(sudo ss -ltnH 'sport = :8080' | awk '{print $4}' | sort -u | tr '\n' ' ')
    [ "$p" = "127.0.0.1:8080 " ] && check port-loopback-only ok "$p" || { check port-loopback-only FAIL "$p"; F="$F port"; }
    sudo docker exec tls-proxy wget -q -T 10 -O - http://172.30.10.10:8080/health 2>&1 | grep -q ok && check tls-proxy-reaches-llama ok || { check tls-proxy-reaches-llama FAIL; F="$F tls-proxy"; }
    if [ -s "$R/compose.g" ]; then
      sudo docker logs llama-server 2>&1 | grep -qiE 'failed to mlock|mlock.*(fail|error)' && { check mlock FAIL "see router log"; F="$F mlock"; } || check mlock ok
    fi
    $PY probe --out "$R" --ini "$R/models.ini.g" --label router-after >> "$R/phases.log" 2>&1; mark "probe router-after rc=$?"
    $PY quality --out "$R" --ini "$R/models.ini.g" --label router-after >> "$R/phases.log" 2>&1; mark "quality router-after rc=$?"
    c=$($PY compare --out "$R" --ini "$R/models.ini.g" 2>&1) && check speed-quality-vs-before ok "$c" || { check speed-quality-vs-before FAIL "$c"; F="$F compare"; }
    $PY pause --out "$R" --ini "$R/models.ini.g" --label after >> "$R/phases.log" 2>&1 && check pause-repro-answer-finishes ok || { check pause-repro-answer-finishes FAIL; F="$F pause"; }
  fi
  if [ -z "$F" ]; then APPLIED=1; mark "apply OK: chain G config live"; else check apply FAIL "$F"; rollback "failed:$F"; fi
else
  mark "no decision: router back on the before-g files"
  cp -p "$R/models.ini.before-g" "$INI"; router_up; gate $MAIN; mark "router back, main gate rc=$?"
fi

# 4. Open WebUI chat default: thinking with a budget
if health; then
  DB=/srv/webui/data/webui.db; BAK=/srv/webui/data/webui.db.bak-chain-g-$(date -u +%Y%m%dT%H%M%SZ)
  sudo python3 -I -c "import sqlite3,sys;s=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro',uri=True);d=sqlite3.connect(sys.argv[2]);s.backup(d);d.close();print(sqlite3.connect(sys.argv[2]).execute('pragma integrity_check').fetchone()[0])" "$DB" "$BAK" > "$R/owui-backup.txt" 2>&1
  if grep -qx ok "$R/owui-backup.txt" && [ "$(sudo stat -c %s "$BAK")" -gt 100000 ]; then
    echo "webui.db backup $BAK ($(sudo stat -c %s "$BAK") bytes, integrity ok)" >> "$R/owui.txt"
    $OWUI dry $BUDGET $MAIN $UNC < $G/owui-defaults.py >> "$R/owui.txt" 2>&1
    $OWUI apply $BUDGET $MAIN $UNC < $G/owui-defaults.py > "$R/owui-before-g.json" 2>> "$R/owui.txt"; arc=$?
    if [ $arc = 0 ] && $OWUI check $BUDGET $MAIN $UNC < $G/owui-defaults.py >> "$R/owui.txt" 2>&1; then
      check owui-thinking-budget ok "$BUDGET tokens, main + uncensored"
    else
      check owui-thinking-budget FAIL "apply rc=$arc, see owui.txt; restoring"
      [ -s "$R/owui-before-g.json" ] && $OWUI restore $BUDGET $MAIN $UNC "$(grep -m1 '^{' "$R/owui-before-g.json")" < $G/owui-defaults.py >> "$R/owui.txt" 2>&1
    fi
  else
    check owui-thinking-budget FAIL "webui.db backup not ok ($(cat "$R/owui-backup.txt" | tail -n1)), nothing changed"
  fi
else
  check owui-thinking-budget FAIL "router not healthy, skipped"
fi

# 5. usage pill live test
sudo cp /etc/ai-status/benchmark "$R/ai-status-benchmark.before-g" 2>/dev/null
sudo rm -f /etc/ai-status/benchmark
bash /home/ai/HomeLab-AI-Server/Docker/AI-Status/test-live.sh full > "$R/pill.txt" 2>&1; prc=$?
if grep -q 'other containers run' "$R/pill.txt"; then check pill-live SKIP "$(grep 'other containers run' "$R/pill.txt")"
elif [ $prc = 0 ]; then check pill-live ok
else check pill-live FAIL "see pill.txt"; fi

cp -p "$INI" "$R/models.ini.live"; cp -p "$ENVF" "$R/env.live"; cp -p "$COMPOSE" "$R/compose.live"
$PY summary --out "$R" --ini "$R/models.ini.before-g" > /dev/null 2>&1
cat "$R/summary.txt" >> $L 2>/dev/null
mark "live: $([ "$APPLIED" = 1 ] && echo 'chain-g config (copy models.ini.live, env.live, compose.live back into the repo on fastpi)' || echo 'unchanged (before-g files)')"
mark "chain-g done"
