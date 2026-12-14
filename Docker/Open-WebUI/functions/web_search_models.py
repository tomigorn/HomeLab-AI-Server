# Runs inside the open-webui container: native function calling with only the web_search tool for the given models and in the model defaults (future models), every built-in tool off; idempotent, through Open WebUI's own API.
# Usage: python web_search_models.py <model id> [<model id> ...]
import asyncio
import json
import sys
import urllib.parse
import urllib.request
from datetime import timedelta

from open_webui.models.auths import Auths
from open_webui.models.users import Users
from open_webui.utils.auth import create_token

API = "http://127.0.0.1:8080/api/v1"
TOOL = "web_search"


def call(token, method, path, data=None):
    req = urllib.request.Request(API + path, method=method, data=json.dumps(data).encode() if data is not None else None, headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
    with urllib.request.urlopen(req) as resp:
        return json.loads(resp.read() or b"null")


def web_search_only(meta: dict) -> dict:
    meta = dict(meta or {})
    meta["toolIds"] = [TOOL]
    meta["capabilities"] = {**(meta.get("capabilities") or {}), "builtin_tools": False, "web_search": True}
    meta["builtinTools"] = {k: False for k in (meta.get("builtinTools") or {})}
    return meta


async def main(model_ids):
    admin = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(admin.id, None)
    token = create_token({"id": admin.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=5))  # leak-check: ok
    for mid in model_ids:
        model = call(token, "GET", "/models/model?id=" + urllib.parse.quote(mid))
        model["meta"] = web_search_only(model["meta"])
        model["params"] = {**(model.get("params") or {}), "function_calling": "native"}
        call(token, "POST", "/models/model/update", model)
        m = call(token, "GET", "/models/model?id=" + urllib.parse.quote(mid))
        print(mid, "toolIds", m["meta"].get("toolIds"), "function_calling", m["params"].get("function_calling"), "capabilities", m["meta"].get("capabilities"), "builtin on", [k for k, v in (m["meta"].get("builtinTools") or {}).items() if v])
    cfg = call(token, "GET", "/configs/models")
    cfg["DEFAULT_MODEL_METADATA"] = web_search_only(cfg.get("DEFAULT_MODEL_METADATA"))
    cfg["DEFAULT_MODEL_PARAMS"] = {**(cfg.get("DEFAULT_MODEL_PARAMS") or {}), "function_calling": "native"}
    cfg = call(token, "POST", "/configs/models", cfg)
    d = cfg["DEFAULT_MODEL_METADATA"]
    print("defaults toolIds", d.get("toolIds"), "function_calling", cfg["DEFAULT_MODEL_PARAMS"].get("function_calling"), "capabilities", d.get("capabilities"), "builtin on", [k for k, v in (d.get("builtinTools") or {}).items() if v])


asyncio.run(main(sys.argv[1:]))
