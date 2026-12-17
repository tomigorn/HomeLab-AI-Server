#!/usr/bin/env bash
# After any Open WebUI image update (and after `docker compose up -d`): fails loudly when custom.css or loader.js (usage pill) no longer matches the built frontend, or the tool privacy hook lost its place. Read-only. Run on ai-server: bash post-update-check.sh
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
# Usage pill (loader.js, README "Is the AI busy?"): index.html must still load /static/loader.js, and it must be our file
h=$(dk exec $C grep -c 'src="/static/loader.js"' /app/build/index.html 2>/dev/null)
check pill.loader-tag "$([ "${h:-0}" -ge 1 ] && echo 1 || echo 0)" "index.html no longer loads /static/loader.js (Open WebUI changed its hook): the usage pill is gone"
lj=$(dk exec $C python -c "import urllib.request;print(urllib.request.urlopen('http://127.0.0.1:8080/static/loader.js').read().decode(),end='')" 2>/dev/null)
check pill.loader-served "$([ "$lj" = "$(cat "$(dirname "$0")/loader.js")" ] && echo 1 || echo 0)" "/static/loader.js differs from the repo file (mount missing? container not recreated?)"
st=$(dk exec $C python -c "import urllib.request;print(urllib.request.urlopen('http://172.30.10.13:8090/ai-status',timeout=5).read().decode(),end='')" 2>/dev/null)
case "$st" in *'"state":'*) ok=1;; *) ok=0;; esac
check pill.status-service "$ok" "ai-status (Docker/AI-Status, 172.30.10.13:8090) does not answer: the pill shows grey"
b=$(dk exec $C python -c "import sqlite3;print(sqlite3.connect('file:/app/backend/data/webui.db?mode=ro',uri=True).execute(\"select value from config where key='ui.banners'\").fetchone()[0])" 2>/dev/null)
case "$b" in *'"type":"warning"'*'"dismissible":false'*) ok=1;; *) ok=0;; esac
check banner.config "$ok" "ui.banners is not type warning + dismissible false"
# Keep/Release: custom.css shows only the button that fits the box (amber/red alert colours, #response-content-container, id="message-…", aria-label on action buttons)
k=$(dk exec -i $C python - 2>/dev/null <<'PY'
import glob, re
ok = {"alert-colors": False, "content-container": False, "action-aria": False, "message-id": False}
for f in glob.glob("/app/build/_app/immutable/**/*.js", recursive=True):
    s = open(f, encoding="utf-8", errors="ignore").read()
    if 'WARNING:{border:"border-yellow-500"' in s and 'CAUTION:{border:"border-rose-500"' in s:
        ok["alert-colors"] = True
    if 'id="response-content-container"' in s:
        ok["content-container"] = True
    if re.search(r'id="message-\$\{|"id",`message-\$\{|`message-\$\{', s):
        ok["message-id"] = True
    i = s.find('icon.includes("data:image/svg")')
    while i >= 0:
        if '"aria-label"' in s[max(0, i - 1500):i]:
            ok["action-aria"] = True
        i = s.find('icon.includes("data:image/svg")', i + 1)
for k, v in ok.items():
    print(("ok    " if v else "FAIL  ") + "keepbtn." + k)
PY
)
echo "${k:-FAIL  keepbtn.scan: no output}"
case "$k" in *FAIL*|'') fail=1;; esac
# Privacy for tools (functions/tool_privacy.py) wraps the chat's tools from a "request" filter: needs tools in the metadata before that filter runs, and get_updated_tool_function
p=$(dk exec -i $C python - 2>/dev/null <<'PY'
import inspect
from open_webui.utils import middleware, tools
src = inspect.getsource(middleware.process_chat_payload)
a, b = src.find("metadata['tools'] = tools_dict"), src.find("filter_type='request'")
print(("ok    " if 0 <= a < b else "FAIL  ") + "privacy.request-after-tools")
print(("ok    " if hasattr(tools, "get_updated_tool_function") else "FAIL  ") + "privacy.updated-tool-function")
PY
)
echo "${p:-FAIL  privacy.scan: no output}"
case "$p" in *FAIL*|'') fail=1;; esac
# Images (functions/image_generate.py, image_setup.py, docs/specs/image-generation.md): the actions call Open WebUI's own image code; the ComfyUI connection must keep its workflows and stay on the queue's gate; users without the image button
i=$(dk exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR $C python - 2>/dev/null <<'PY'
import asyncio, inspect
from open_webui.routers import images
from open_webui.models.config import Config
ok = lambda c, n: print(("ok    " if c else "FAIL  ") + n)
ok(all(hasattr(images, f) for f in ("image_generations", "image_edits", "CreateImageForm", "EditImageForm")), "images.functions")
ok("metadata" in inspect.signature(images.image_generations).parameters, "images.metadata-links-chat")
async def main():
    from open_webui.utils.images.connections import IMAGE_CONNECTIONS_CONFIG_KEY
    c = next((x for x in await Config.get(IMAGE_CONNECTIONS_CONFIG_KEY) or [] if x.get("id") == "comfyui-local"), {})
    ok(c.get("url") == "http://172.30.10.10:8188", "images.connection-via-gate")
    ok(bool((c.get("config") or {}).get("workflow")) and bool((c.get("config") or {}).get("edit_workflow")), "images.workflows-kept")
    perms = await Config.get("user.permissions") or {}
    ok((perms.get("features") or {}).get("image_generation") is False, "images.users-no-button")
asyncio.run(main())
PY
)
echo "${i:-FAIL  images.scan: no output}"
case "$i" in *FAIL*|'') fail=1;; esac
[ $fail = 0 ] && echo "all ok" || { echo "FAILED: the banner X, the Activity feed or both Keep/Release buttons may be visible again (fix custom.css), or the usage pill is gone (loader.js, ai-status), or tool_privacy no longer sees the tools (privacy.*: tool arguments would leave unscrubbed, only web-fetch's own /search and /load rules still apply), or the image actions lost their hooks (images.*: rerun sudo ai-image-model set ..., bash functions/install.sh)"; exit 1; }
