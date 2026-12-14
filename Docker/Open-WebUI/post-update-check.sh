#!/usr/bin/env bash
# After any Open WebUI image update (and after `docker compose up -d`): fails loudly when custom.css no longer matches the built frontend. Read-only. Run on ai-server: bash post-update-check.sh
set -u
C=open-webui
dk() { sudo -n docker "$@"; }
fail=0
check() { # id, ok(0/1), detail
  if [ "$2" = 1 ]; then echo "ok    $1"; else echo "FAIL  $1: $3"; fail=1; fi
}
B=/app/build/_app/immutable
x=$(dk exec $C grep -rhoE '<button class="[^"]*">&times;</button>' $B/chunks 2>/dev/null | grep -F 'text-base-400' | head -1)
check banner.x-markup "$([ -n "$x" ] && echo 1 || echo 0)" "no built X button '<button class=\"...\">&times;</button>' (Banner component changed)"
for need in -translate-y-\[1px\] ms-1.5 text-base-400; do
  case "$x" in *"$need"*) ok=1;; *) ok=0;; esac
  check "banner.x-class $need" $ok "X button markup is now: ${x:-none}"
done
n=$(dk exec $C grep -rlF 'activity-heading' $B 2>/dev/null | grep -vc '\.map$')
check activity.heading-id "$([ "$n" -ge 1 ] && echo 1 || echo 0)" "no built file has id activity-heading"
served=$(dk exec $C python -c "import urllib.request;print(urllib.request.urlopen('http://127.0.0.1:8080/static/custom.css').read().decode(),end='')" 2>/dev/null)
repo=$(cat "$(dirname "$0")/custom.css")
check css.served "$([ "$served" = "$repo" ] && echo 1 || echo 0)" "/static/custom.css differs from the repo file (mount missing? container not recreated?)"
b=$(dk exec $C python -c "import sqlite3;print(sqlite3.connect('file:/app/backend/data/webui.db?mode=ro',uri=True).execute(\"select value from config where key='ui.banners'\").fetchone()[0])" 2>/dev/null)
case "$b" in *'"type":"warning"'*'"dismissible":false'*) ok=1;; *) ok=0;; esac
check banner.config "$ok" "ui.banners is not type warning + dismissible false"
[ $fail = 0 ] && echo "all ok" || { echo "FAILED: the banner X or the Activity feed may be visible again; fix custom.css"; exit 1; }
