# Runs inside the open-webui container (spec docs/specs/image-generation.md): the image presets and the ComfyUI connection through Open WebUI's own API and code.
# Usage (stdin = this file): python - presets | get | apply | test generate|edit
#   apply reads IMAGE_APPLY (JSON: {"generate": {"name", "workflow", "nodes"}, "edit": {...}}; a missing task keeps its current setting)
#   test makes one image through Open WebUI's own image code as the owner and deletes it again; prints "ok <seconds>"
import asyncio
import base64
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

API = "http://127.0.0.1:8080/api/v1"
MAIN, UNCENSORED = "qwen4-35b-a3b", "qwen4-35b-a3b-uncensored"
# Who gets the image presets: "owner" now; later "ai-users" (spec item 8, one-line change)
IMAGE_FOR = "owner"
# The image gate in Docker/Llama-Queue (ComfyUI itself is on the internal network "comfy")
GATE = "http://172.30.10.10:8188"
CONNECTION = "comfyui-local"
TEST_PROMPT = {"generate": "A small red lighthouse on a rocky coast at dusk, photo", "edit": "Make the sky dark blue"}
SYSTEM = """You help the user make one image, or change an uploaded photo, with a local image model.
- Clear request: write the image prompt right away. Ask 1-3 short questions in one message only when the answer changes the image a lot (subject, style, format, mood); never ask about details you can choose well yourself.
- New image: answer with one block in exactly this format, in English, then one short line in the user's language: "Press 🎨 Generate below, or ✏️ Change to adjust."
```image
prompt: <detailed prompt, 40-120 words: subject, action, setting, composition, style or medium, lighting, colours; camera and lens for photos; quoted text if the image shows words>
negative: <short list of things to avoid>
size: <1024x1024 square, 1216x832 landscape or 832x1216 portrait>
```
- The user uploaded a photo and wants it changed: answer with this block instead, then the same short line:
```image-edit
instruction: <one clear English instruction: what to change, and what must stay as it is>
```
- After an image, a change request gets a new full block. Never describe the image as if you had seen the result."""
PRESETS = {
    "image": dict(name="🎨 Image", base=MAIN, actions=["image_generate", "image_change"], description="Make or change an image (local, the chat AI pauses meanwhile). Describe it, or upload a photo and say what to change."),
    "image-uncensored": dict(
        name="🎨 Image ⚠️ UNCENSORED · deleted after 7 days unless 📌 Keep",
        base=UNCENSORED,
        actions=["image_generate", "image_change", "keep_chat", "release_chat"],
        description="Uncensored image chat: adult, violence, satire allowed; minors and real people stay blocked. Deleted 7 days after the last message unless 📌 Keep.",
    ),
}


def call(token, method, path, data=None):
    req = urllib.request.Request(API + path, method=method, data=json.dumps(data).encode() if data is not None else None, headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req) as resp:
            return json.loads(resp.read() or b"null")
    except urllib.error.HTTPError as e:
        if e.code == 404 and method == "GET":
            return None
        raise SystemExit(f"{method} {path}: {e.code} {e.read().decode()[:300]}")


def grants(token, owner_id):
    if IMAGE_FOR == "owner":
        return [{"principal_type": "user", "principal_id": owner_id, "permission": "read"}]
    groups = call(token, "GET", "/groups/") or []
    gid = next(g["id"] for g in groups if g["name"] == IMAGE_FOR)
    return [{"principal_type": "group", "principal_id": gid, "permission": "read"}]


def preset_form(pid, base_meta, access):
    p = PRESETS[pid]
    meta = {k: v for k, v in (base_meta or {}).items() if k in ("builtinTools", "capabilities", "profile_image_url")}
    meta["builtinTools"] = {k: False for k in (meta.get("builtinTools") or {})}
    meta["capabilities"] = {**(meta.get("capabilities") or {}), "builtin_tools": False, "vision": True, "image_generation": False}
    meta.update(description=p["description"], actionIds=list(p["actions"]), toolIds=[], skillIds=[])
    params = {"system": SYSTEM, "custom_params": {"reasoning_budget_tokens": 1024}}  # leak-check: ok
    return {"id": pid, "base_model_id": p["base"], "name": p["name"], "meta": meta, "params": params, "access_grants": access, "is_active": True}


def lock_users(token):
    """Open WebUI's own image button (chat input) follows the same rule: off for users while the presets are owner-only (admins always have it)."""
    perms = call(token, "GET", "/users/default/permissions")
    want = IMAGE_FOR != "owner"
    if (perms.get("features") or {}).get("image_generation") != want:
        perms["features"] = {**(perms.get("features") or {}), "image_generation": want}
        perms = call(token, "POST", "/users/default/permissions", perms)
    return perms["features"]["image_generation"]


def connection(cfg):
    for c in cfg.get("IMAGE_CONNECTIONS") or []:
        if c.get("id") == CONNECTION:
            return c
    return None


def merged(cfg, apply, key):
    """The images config with the chosen workflows; the key is the llama API key the gate checks."""
    old = connection(cfg) or {}
    conf = dict(old.get("config") or {})
    for task, wk, nk in (("generate", "workflow", "nodes"), ("edit", "edit_workflow", "edit_nodes")):
        if task in apply:
            conf[wk] = json.dumps(apply[task]["workflow"])
            conf[nk] = apply[task]["nodes"]
    conf.setdefault("size", "1024x1024")
    conn = {"id": CONNECTION, "name": "ComfyUI (local, via the queue)", "type": "comfyui", "url": GATE, "key": key, "config": conf}
    others = [c for c in cfg.get("IMAGE_CONNECTIONS") or [] if c.get("id") != CONNECTION]
    return {
        **{k: cfg.get(k) for k in ("IMAGE_GENERATION_DEFAULT_MODEL", "IMAGE_EDIT_DEFAULT_MODEL")},
        "ENABLE_IMAGE_GENERATION": True,
        "ENABLE_IMAGE_EDIT": True,
        "ENABLE_IMAGE_PROMPT_GENERATION": False,
        "IMAGE_CONNECTIONS": others + [conn],
    }


def unet(workflow):
    """The diffusion model file a stored workflow loads (Open WebUI keeps no model name, ai-image-model maps the file back)."""
    try:
        wf = json.loads(workflow) if isinstance(workflow, str) else workflow or {}
    except ValueError:
        return None
    return next((n["inputs"].get("unet_name") for n in wf.values() if isinstance(n, dict) and n.get("class_type") == "UNETLoader"), None)


def summary(cfg):
    conf = (connection(cfg) or {}).get("config") or {}
    return {"generate": unet(conf.get("workflow")), "edit": unet(conf.get("edit_workflow")), "enabled": cfg.get("ENABLE_IMAGE_GENERATION"), "edit_enabled": cfg.get("ENABLE_IMAGE_EDIT"), "url": (connection(cfg) or {}).get("url")}


async def test(task, owner):
    from fastapi import Request

    from open_webui.main import app
    from open_webui.models.files import Files
    from open_webui.routers.images import CreateImageForm, EditImageForm, image_edits, image_generations

    req = Request({"type": "http", "app": app, "headers": [], "method": "POST", "path": "/", "query_string": b""})
    t = time.monotonic()
    if task == "generate":
        files = await image_generations(req, CreateImageForm(prompt=TEST_PROMPT["generate"], size="1024x1024", n=1), user=owner)
    else:
        from PIL import Image

        buf = __import__("io").BytesIO()
        Image.new("RGB", (512, 512), (200, 220, 240)).save(buf, "PNG")
        src = "data:image/png;base64," + base64.b64encode(buf.getvalue()).decode()
        files = await image_edits(req, EditImageForm(image=src, prompt=TEST_PROMPT["edit"]), user=owner)
    took = time.monotonic() - t
    if not files:
        raise SystemExit(f"test {task}: no image")
    for f in files:
        await Files.delete_file_by_id(f["id"])
    print(f"ok {took:.1f}")


async def main(cmd, arg):
    from datetime import timedelta

    from open_webui.models.auths import Auths
    from open_webui.models.users import Users
    from open_webui.utils.auth import create_token

    owner = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(owner.id, None)
    token = create_token({"id": owner.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=5))  # leak-check: ok

    if cmd == "get":
        print(json.dumps(summary(call(token, "GET", "/images/config"))))
    elif cmd == "apply":
        apply = json.loads(base64.b64decode(os.environ["IMAGE_APPLY"]))
        lock_users(token)
        cfg = call(token, "POST", "/images/config/update", merged(call(token, "GET", "/images/config"), apply, os.environ.get("OPENAI_API_KEY", "")))
        print(json.dumps(summary(cfg)))
    elif cmd == "presets":
        print("users may use the image button:", lock_users(token))
        access = grants(token, owner.id)
        base_meta = call(token, "GET", "/models/model?id=" + urllib.parse.quote(MAIN))["meta"]
        for pid in PRESETS:
            form = preset_form(pid, base_meta, access)
            if call(token, "GET", "/models/model?id=" + urllib.parse.quote(pid)) is None:
                call(token, "POST", "/models/create", form)
            else:
                call(token, "POST", "/models/model/update", form)
            call(token, "POST", "/models/model/access/update", {"id": pid, "access_grants": access})
            m = call(token, "GET", "/models/model?id=" + urllib.parse.quote(pid))
            print(pid, "base", m["base_model_id"], "actions", m["meta"]["actionIds"], "access", [(g["principal_type"], g["permission"]) for g in m.get("access_grants") or []])
    elif cmd == "test":
        try:
            await test(arg, owner)
        except BaseException as e:
            print(f"test {arg} failed: {str(e)[:300] or type(e).__name__}")
            raise SystemExit(1)
    else:
        raise SystemExit("usage: python - presets | get | apply | test generate|edit")


if __name__ == "__main__":
    asyncio.run(main(sys.argv[1] if len(sys.argv) > 1 else "", sys.argv[2] if len(sys.argv) > 2 else ""))
