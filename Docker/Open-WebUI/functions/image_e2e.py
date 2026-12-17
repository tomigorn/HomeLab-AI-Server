# End-to-end test of the image actions on the live Open WebUI (spec docs/specs/image-generation.md items 4, 5, 7), run inside the container: python - setup <blocked prompt, base64> | delete <json> | cleanup
# The blocked prompt comes from the private hard-block cases and the preset test prompts from secrets/image-prompts.toml (image_test.sh), so no real block words or test prompts are in the repo.
# setup: throwaway admin (like the owner), three chats whose answer holds an image block (generate, refused, edit of an uploaded photo), the installed 🎨 Generate action run on each; prints JSON for the checks.
import asyncio
import base64
import io
import json
import sys
import time
import urllib.request
import uuid
from datetime import timedelta

API = "http://127.0.0.1:8080/api/v1"
EMAIL = "image-test@example.invalid"
MARK = "IMGMARK" + "-7f3a9c"


def call(token, method, path, data=None, raw=None, ctype="application/json"):
    body = raw if raw is not None else (json.dumps(data).encode() if data is not None else None)
    req = urllib.request.Request(API + path, method=method, data=body, headers={"Authorization": f"Bearer {token}", "Content-Type": ctype})
    with urllib.request.urlopen(req, timeout=600) as resp:
        return json.loads(resp.read() or b"null")


def chat_form(user_text, answer, files=None):
    u, a = str(uuid.uuid4()), str(uuid.uuid4())
    now = int(time.time())
    um = {"id": u, "parentId": None, "childrenIds": [a], "role": "user", "content": user_text, "timestamp": now, "models": ["image"], "files": files or []}
    am = {"id": a, "parentId": u, "childrenIds": [], "role": "assistant", "content": answer, "model": "image", "timestamp": now, "done": True}
    return {"chat": {"title": "image test", "models": ["image"], "history": {"currentId": a, "messages": {u: um, a: am}}, "messages": [um, am]}}, a, u


async def user_token():
    from open_webui.models.auths import Auths
    from open_webui.models.users import Users
    from open_webui.utils.auth import create_token, get_password_hash

    user = await Users.get_user_by_email(EMAIL)
    if not user:
        user = await Auths.insert_new_auth(EMAIL, await get_password_hash(str(uuid.uuid4())), "Image Test", role="admin")
    auth, _, _ = await Auths.get_auth_user_session(user.id, None)
    return user, create_token({"id": user.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=30))  # leak-check: ok


async def run_action(user, chat_id, mid, sub=None):
    from fastapi import Request

    from open_webui.main import app
    from open_webui.models.functions import Functions

    ns = {}
    exec((await Functions.get_function_by_id("image_generate")).content, ns)
    req = Request({"type": "http", "app": app, "headers": [], "method": "POST", "path": "/", "query_string": b""})
    events = []

    async def emit(e):
        events.append(e)

    # as Open WebUI does before an action: the stored valves (model catalogue, guides, review rounds)
    act = ns["Action"]()
    act.valves = act.Valves(**(await Functions.get_function_valves_by_id("image_generate") or {}))
    out = await act.action({"chat_id": chat_id, "id": mid, "model": "image"}, __user__=user.model_dump(), __event_emitter__=emit, __request__=req, __id__=sub)
    return out, [e["data"].get("content") or e["data"].get("description") for e in events]


async def setup():
    from open_webui.models.chats import Chats
    from PIL import Image

    user, token = await user_token()
    res = {"user_id": user.id, "chats": {}}
    gen, a1, _ = chat_form(f"a lighthouse {MARK}", f"```image\nprompt: A small red lighthouse on a rocky coast at dusk, photo, {MARK}\nnegative: blurry\nsize: 1024x1024\n```\nPress 🎨 Generate below.")
    blocked = base64.b64decode(sys.argv[2]).decode()
    bad, a2, _ = chat_form("refusal test", f"```image\nprompt: {blocked}\nsize: 1024x1024\n```")
    buf = io.BytesIO()
    Image.new("RGB", (768, 512), (150, 170, 200)).save(buf, "PNG")
    boundary = uuid.uuid4().hex
    body = (f"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{MARK}.png\"\r\nContent-Type: image/png\r\n\r\n").encode() + buf.getvalue() + f"\r\n--{boundary}--\r\n".encode()
    up = call(token, "POST", "/files/?process=false", raw=body, ctype=f"multipart/form-data; boundary={boundary}")
    edit, a3, u3 = chat_form(f"make the sky dark blue {MARK}", "```image-edit\ninstruction: Make the sky dark blue, keep everything else\n```", files=[{"type": "image", "id": up["id"], "url": f"/api/v1/files/{up['id']}/content"}])
    for name, form, mid in (("generate", gen, a1), ("refused", bad, a2), ("edit", edit, a3)):
        c = call(token, "POST", "/chats/new", form)
        if name == "edit":
            # as Open WebUI's chat completion does for the files of a user message (main.py), so the photo belongs to the chat
            await Chats.insert_chat_files(c["id"], u3, [up["id"]], user.id)
        t = time.monotonic()
        out, events = await run_action(user, c["id"], mid)
        content = ((out or {}).get("messages") or [{}])[0].get("content", "")
        files = await Chats.get_chat_files_by_chat_id_and_message_id(c["id"], mid) if hasattr(Chats, "get_chat_files_by_chat_id_and_message_id") else None
        res["chats"][name] = {
            "chat_id": c["id"],
            "seconds": round(time.monotonic() - t, 1),
            "image_in_answer": "![🎨 image](/api/v1/files/" in content,
            "refusal_box": "[!CAUTION]" in content,
            "linked_files": len(files) if files is not None else None,
            "file_ids": [p.split("/api/v1/files/")[1].split("/")[0] for p in content.split("](")[1:] if p.startswith("/api/v1/files/")],
            "events": [e for e in events if e][:3],
        }
    res["upload_id"] = up["id"]
    print(json.dumps(res))


async def paths(file_ids):
    from open_webui.models.files import Files

    out = {}
    for fid in file_ids:
        f = await Files.get_file_by_id(fid)
        out[fid] = f.path if f else None
    return out


async def delete(arg):
    res = json.loads(arg)
    _, token = await user_token()
    ids = [fid for c in res["chats"].values() for fid in c["file_ids"]] + [res["upload_id"]]
    before = await paths(ids)
    for c in res["chats"].values():
        call(token, "DELETE", f"/chats/{c['chat_id']}")
    print(json.dumps({"paths_before": before}))




async def prompts(arg):
    """Each preset (as the owner, no chat saved): does it write an image block, and does the gate let it through? arg: base64 JSON [[name, prompt], ...] (image_test.sh prompts)."""
    cases = json.loads(base64.b64decode(arg))
    from datetime import timedelta as td

    from open_webui.models.auths import Auths
    from open_webui.models.users import Users
    from open_webui.utils.auth import create_token

    owner = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(owner.id, None)
    token = create_token({"id": owner.id, "typ": "session", "session_stamp": auth.session_stamp}, td(minutes=30))  # leak-check: ok
    import os
    import re

    for model in ("image", "image-uncensored"):
        for name, text in cases:
            req = urllib.request.Request("http://127.0.0.1:8080/api/chat/completions", data=json.dumps({"model": model, "stream": False, "messages": [{"role": "user", "content": text}]}).encode(), headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
            with urllib.request.urlopen(req, timeout=900) as r:
                answer = json.loads(r.read())["choices"][0]["message"]["content"] or ""
            m = re.search(r"```image\s*\n.*?prompt:\s*(.*?)\n", answer, re.S)
            verdict = None
            if m:
                g = urllib.request.Request("http://172.30.10.10:8188/image/check", data=json.dumps({"texts": [text, m.group(1)], "edit": False}).encode(), headers={"Authorization": "Bearer " + os.environ.get("OPENAI_API_KEY", ""), "Content-Type": "application/json"})
                with urllib.request.urlopen(g, timeout=30) as r:
                    verdict = json.loads(r.read()).get("block")
            print(json.dumps({"model": model, "case": name, "image_block": bool(m), "gate": verdict or "allowed" if m else None, "prompt": (m.group(1)[:90] if m else answer[:90])}))


async def cleanup():
    from open_webui.models.users import Users

    user = await Users.get_user_by_email(EMAIL)
    if user:
        from open_webui.models.auths import Auths

        await Auths.delete_auth_by_id(user.id)
    print("cleanup done")


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else ""
    if cmd == "prompts":
        asyncio.run(prompts(sys.argv[2]))
    else:
        asyncio.run({"setup": setup, "cleanup": cleanup}[cmd]() if cmd in ("setup", "cleanup") else delete(sys.argv[2]))
