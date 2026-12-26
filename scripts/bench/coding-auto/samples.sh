#!/usr/bin/env bash
# Real Cline runs on the sample projects, graded by hidden tests the AI never sees. On ai-server:
#   samples.sh <out dir> "<ways>" [sample ...]     ways: normal hard auto; e.g. samples.sh /tmp/s1 "normal hard" 1-bughunt-js
# RULES=1 puts samples/AGENTS.md into the project first.
# SAMPLE_API and SAMPLE_MODEL: another server on the benchmark network and its model.
# LOOP=<earlier out dir> goes over finished runs again: a new Cline session gets the task, the finished project and samples/REVIEW.md, and fixes what it finds.
# Cline works in a container that reaches nothing but the model; the tests run on a copy inside one without any network.
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"
out=$(mkdir -p "$1" && readlink -f "$1"); ways=$2; shift 2
[ $# -gt 0 ] || set -- $(ls "$here/samples" | grep '^[0-9]')
image=cline-samples:3.0.77
if ! sudo docker image inspect "$image" >/dev/null 2>&1; then
  sudo docker build --network host -t "$image" - 2>&1 <<'EOF' | tail -2
FROM node:24-slim AS node
FROM rust:1.91-slim
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm && apt-get update && apt-get install -y --no-install-recommends git ripgrep ca-certificates python3 && rustup component add clippy rustfmt && npm install -g cline@3.0.77 && useradd -m -u 1500 dev && chmod -R a+rwX /usr/local/cargo
USER dev
WORKDIR /work
EOF
fi
bash /home/ai/bench/aider/isolation.sh up >/dev/null
awake=0
[ -e /etc/ai-keep-awake ] || { awake=1; sudo touch /etc/ai-keep-awake /etc/ai-status/benchmark; }
# the proxy container alone would keep the machine from switching itself off
trap '[ $awake = 1 ] && { sudo rm -f /etc/ai-keep-awake /etc/ai-status/benchmark; bash /home/ai/bench/aider/isolation.sh down; }' EXIT
K=$(head -n1 "$here/../../../Docker/Llama-Cpp/secrets/api-keys"); export K

grade() { # <project> <hidden dir>
  local to run
  case "$(ls "$2")" in
    *.rs) to=tests; run='cargo test --offline --test hidden -- --test-threads=4 2>&1 | grep -E "^test |test result|^error|SIG|overflow" | tail -40; echo "clippy: $(cargo clippy --offline 2>&1 | grep -cE "^(warning|error)")"' ;;
    *.py) to=tests; run='python3 -m unittest -v tests.test_hidden 2>&1 | grep -E "\.\.\. |^Ran|^FAILED|^OK|Error" | tail -40' ;;
    *.js) to=test; run='node --test --test-reporter=tap test/hidden.test.js 2>&1 | grep -E "^(not )?ok|^# (pass|fail)" | tail -40' ;;
  esac
  sudo docker run --rm --network none --memory 4g --pids-limit 512 -e RUN="$run" -v "$1:/in:ro" -v "$2:/hidden:ro" "$image" \
    sh -c "mkdir /tmp/w && cd /in && tar --exclude=./target --exclude=./.git -cf - . | tar -xf - -C /tmp/w && cd /tmp/w && mkdir -p $to && cp /hidden/* $to/ && timeout 400 sh -c \"\$RUN\""
}

for s in "$@"; do
  for way in $ways; do
    d="$out/$s-$way"; [ -e "$d" ] && continue
    from="$here/samples/$s/start"; [ "${LOOP:-}" ] && from="$LOOP/$s-$way/work"
    [ -d "$from" ] || continue
    mkdir -p "$d/work"; tar -C "$from" --exclude=./target --exclude=./.git -cf - . | tar -C "$d/work" -xf -
    [ "${RULES:-}" ] && cp "$here/samples/AGENTS.md" "$d/work/AGENTS.md"
    git -C "$d/work" init -q; git -C "$d/work" add -A; git -C "$d/work" -c user.name=bench -c user.email=bench@localhost commit -qm start
    chmod -R a+rwX "$d/work"
    TASK=$(cat "$here/samples/$s/TASK.md"); [ "${LOOP:-}" ] && TASK="$(cat "$here/samples/REVIEW.md")

$TASK"
    if [ "${LOOP:-}" ]; then TASK="$TASK #normal"; elif [ "$way" != auto ]; then TASK="$TASK #$way"; fi; export TASK
    since=$(date -u +%FT%TZ); t=$(date +%s)
    sudo --preserve-env=K,TASK docker run --rm --name "cline-sample-$$" --network bench-aider-int --memory 6g --pids-limit 1024 --cap-drop ALL --security-opt no-new-privileges -e K -e TASK -e API="${SAMPLE_API:-http://aider-proxy:8080/v1}" -e M="${SAMPLE_MODEL:-coding-auto}" -e CLINE_TRUST_WORKSPACE=1 -v "$d/work:/work" "$image" \
      sh -c 'git config --global --add safe.directory /work; cline auth -p openai -k "$K" -m "$M" -b "$API" >/dev/null 2>&1; unset K; timeout 3000 cline --yolo --json -P openai -m "$M" "$TASK"' > "$d/cline.jsonl" 2> "$d/cline.err"
    code=$?; secs=$(($(date +%s) - t))
    sudo docker logs --since "$since" llama-queue 2>&1 | grep '^coding' > "$d/way.log"
    grade "$d/work" "$here/samples/$s/hidden" > "$d/grade.log" 2>&1
    python3 "$here/line.py" "$d" "$s" "$way" "$secs" "$code"
  done
done | tee -a "$out/result.txt"
