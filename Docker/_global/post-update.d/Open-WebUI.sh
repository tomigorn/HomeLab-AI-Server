# Open WebUI customizations (Docker/CUSTOMIZATIONS.md "Open-WebUI"). Read-only: built frontend files, served static files, config rows (ui.banners, image connection, permissions); never chat data.
if want open-webui; then
  OW=$(dirname "${BASH_SOURCE[0]}")/../../Open-WebUI
  B=/app/build/_app/immutable
  x=$(docker exec open-webui grep -rhoE '<button class="[^"]*">&times;</button>' $B/chunks 2>/dev/null | grep -F 'text-base-400' | head -1)
  check banner.x-markup '^found$' "$([[ -n $x ]] && echo found || echo 'no built X button (Banner component changed)')"
  for need in '-translate-y-[1px]' ms-1.5 text-base-400; do
    check "banner.x-class $need" '^has$' "$([[ $x == *"$need"* ]] && echo has || echo "X button markup is now: ${x:-none}")"
  done
  check activity.heading-id '^[1-9][0-9]*$' "$(docker exec open-webui grep -rlF 'activity-heading' $B 2>/dev/null | grep -vc '\.map$')"
  served() { docker exec open-webui python -c "import urllib.request;print(urllib.request.urlopen('http://127.0.0.1:8080/static/$1').read().decode(),end='')" 2>/dev/null; }
  check css.served '^same$' "$([[ $(served custom.css) == "$(cat "$OW/custom.css")" ]] && echo same || echo '/static/custom.css differs from the repo file')"
  check pill.loader-tag '^[1-9][0-9]*$' "$(docker exec open-webui grep -c 'src="/static/loader.js"' /app/build/index.html 2>/dev/null)"
  check pill.loader-served '^same$' "$([[ $(served loader.js) == "$(cat "$OW/loader.js")" ]] && echo same || echo '/static/loader.js differs from the repo file')"
  check pill.status-service '"state":' "$(docker exec open-webui python -c "import urllib.request;print(urllib.request.urlopen('http://172.30.10.13:8090/ai-status',timeout=5).read().decode()[:60],end='')" 2>/dev/null)"
  check banner.config '^warning undismissible$' "$(b=$(docker exec open-webui python -c "import sqlite3;print(sqlite3.connect('file:/app/backend/data/webui.db?mode=ro',uri=True).execute(\"select value from config where key='ui.banners'\").fetchone()[0])" 2>/dev/null); [[ $b == *'"type":"warning"'*'"dismissible":false'* ]] && echo warning undismissible || echo 'ui.banners is not type warning + dismissible false')"
  while read -r st id; do check "$id" '^ok$' "$st"; done < <(docker exec -i open-webui python - 2>/dev/null <<'PY' || echo "FAIL keepbtn.scan"
import glob, re
ok = {"keepbtn.alert-colors": False, "keepbtn.content-container": False, "keepbtn.action-aria": False, "keepbtn.message-id": False}
for f in glob.glob("/app/build/_app/immutable/**/*.js", recursive=True):
    s = open(f, encoding="utf-8", errors="ignore").read()
    if 'WARNING:{border:"border-yellow-500"' in s and 'CAUTION:{border:"border-rose-500"' in s:
        ok["keepbtn.alert-colors"] = True
    if 'id="response-content-container"' in s:
        ok["keepbtn.content-container"] = True
    if re.search(r'id="message-\$\{|"id",`message-\$\{|`message-\$\{', s):
        ok["keepbtn.message-id"] = True
    i = s.find('icon.includes("data:image/svg")')
    while i >= 0:
        if '"aria-label"' in s[max(0, i - 1500):i]:
            ok["keepbtn.action-aria"] = True
        i = s.find('icon.includes("data:image/svg")', i + 1)
for k, v in ok.items():
    print(("ok" if v else "FAIL"), k)
PY
)
  # tool_privacy wraps the chat's tools from a "request" filter: tools must be in the metadata before that filter runs
  while read -r st id; do check "$id" '^ok$' "$st"; done < <(docker exec -i open-webui python - 2>/dev/null <<'PY' || echo "FAIL privacy.scan"
import inspect
from open_webui.utils import middleware, tools
src = inspect.getsource(middleware.process_chat_payload)
a, b = src.find("metadata['tools'] = tools_dict"), src.find("filter_type='request'")
print("ok" if 0 <= a < b else "FAIL", "privacy.request-after-tools")
print("ok" if hasattr(tools, "get_updated_tool_function") else "FAIL", "privacy.updated-tool-function")
PY
)
  # image actions call Open WebUI's own image code; the ComfyUI connection keeps its workflows and the queue's gate; users have no image button
  while read -r st id; do check "$id" '^ok$' "$st"; done < <(docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python - 2>/dev/null <<'PY' || echo "FAIL images.scan"
import asyncio, inspect
from open_webui.routers import images
from open_webui.models.config import Config
ok = lambda c, n: print("ok" if c else "FAIL", n)
ok(all(hasattr(images, f) for f in ("image_generations", "image_edits", "CreateImageForm", "EditImageForm")), "images.functions")
ok("metadata" in inspect.signature(images.image_generations).parameters, "images.metadata-links-chat")
# 🎨 Generate runs the model the chat AI picked with that model's own workflow, through these (image_generate.run_comfy)
from open_webui.utils.images import comfyui
ok(all(hasattr(comfyui, f) for f in ("ComfyUIWorkflow", "ComfyUICreateImageForm", "ComfyUIEditImageForm", "comfyui_create_image", "comfyui_edit_image", "comfyui_upload_image"))
   and all(hasattr(images, f) for f in ("get_image_data", "get_image_file_item", "load_url_image", "upload_image"))
   and "trusted_base_url" in inspect.signature(images.get_image_data).parameters
   and list(inspect.signature(images.upload_image).parameters)[:5] == ["request", "image_data", "content_type", "metadata", "user"], "images.comfyui-direct")
async def main():
    import json
    from open_webui.models.functions import Functions
    v = await Functions.get_function_valves_by_id("image_generate") or {}
    try:
        cat = json.loads(v.get("models") or "{}")
    except ValueError:
        cat = {}
    ok(v.get("generate_model") in cat and v.get("edit_model") in cat, "images.model-catalogue")
    from open_webui.utils.images.connections import IMAGE_CONNECTIONS_CONFIG_KEY
    c = next((x for x in await Config.get(IMAGE_CONNECTIONS_CONFIG_KEY) or [] if x.get("id") == "comfyui-local"), {})
    ok(c.get("url") == "http://172.30.10.10:8188", "images.connection-via-gate")
    ok(bool((c.get("config") or {}).get("workflow")) and bool((c.get("config") or {}).get("edit_workflow")), "images.workflows-kept")
    perms = await Config.get("user.permissions") or {}
    ok((perms.get("features") or {}).get("image_generation") is False, "images.users-no-button")
    # the closing line under an image block comes from the image_hint outlet, attached to the presets by filterIds
    from open_webui.models.models import Models
    from open_webui.utils.filter import get_model_filter_ids
    hint = await Functions.get_function_by_id("image_hint")
    metas = [(await Models.get_model_by_id(m)).meta.model_dump() for m in ("image", "image-uncensored")]
    ok(bool(hint and hint.is_active) and all(m.get("filterIds") == ["image_hint"] for m in metas)
       and get_model_filter_ids({"info": {"meta": metas[0]}}, [("image_hint", False)]) == ["image_hint"], "images.hint-filter")
asyncio.run(main())
PY
)
  check picker.set-default-class '^[1-9][0-9]*$' "$(docker exec open-webui grep -rlE 'text-\[0\.65rem\][^"]*underline-offset-2' $B 2>/dev/null | grep -vc '\.map$')"
  # every entry of the chat's model picker has its info text; the planner and the unused model stay out of the chat (chat_models.py)
  check open-webui.model-picker '^described, off: 2$' "$(docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python - 2>/dev/null <<'PY'
import asyncio
from open_webui.models.models import Models
async def main():
    rows = await Models.get_all_models()
    bare = [m.id for m in rows if m.is_active and not m.meta.model_dump().get("description")]
    off = [m.id for m in rows if m.id in ("qwen3.8-flash-next", "laguna-s-2.1") and not m.is_active]
    print(f"no info text: {bare}" if bare else "described", f"off: {len(off)}", sep=", ")
asyncio.run(main())
PY
)"
  check open-webui.assistant '^default, for everyone$' "$(docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python - 2>/dev/null <<'PY'
import asyncio
from open_webui.models.config import Config
from open_webui.models.models import Models
async def main():
    m = await Models.get_model_by_id("assistant")
    ok = m and m.is_active and "picture" in (m.meta.model_dump().get("toolIds") or [])
    everyone = m and any(g.principal_id == "*" for g in m.access_grants)
    print("default" if ok and await Config.get("ui.default_models") == "assistant" else "not the default", "for everyone" if everyone else "restricted", sep=", ")
asyncio.run(main())
PY
)"
  check open-webui.loopback-only '^8080/tcp -> 127\.0\.0\.1:[0-9]+$' "$(docker port open-webui | xargs)"
  check open-webui.data-encrypted '^/dev/mapper/open-webui$' "$(findmnt -n -o SOURCE /srv/webui)"
  check open-webui.image-pin '^same ' "$(pinned_image open-webui)"
fi
