# Test data for purge.py, run inside the open-webui container: a throwaway user with uncensored chats aged 8 days (one with file, tag, feedback; one archived; one pinned; one pinned then unpinned), a fresh uncensored chat and an old main-model chat. The pinned, fresh and main ones must survive.
import asyncio
import json
import sqlite3
import time
import urllib.request
import uuid
from datetime import timedelta

from open_webui.models.auths import Auths
from open_webui.models.chats import Chats
from open_webui.models.users import Users
from open_webui.utils.auth import create_token, get_password_hash

API = "http://127.0.0.1:8080/api/v1"
EMAIL = "purge-test@example.invalid"
MARK = "PURGEMARK" + "-7f3a9c"
KEEP = "KEEPMARK" + "-7f3a9c"
UNCENSORED = "qwen4-35b-a3b-uncensored"


def call(token, method, path, data=None, raw=None, ctype="application/json"):
    body = raw if raw is not None else (json.dumps(data).encode() if data is not None else None)
    req = urllib.request.Request(API + path, method=method, data=body, headers={"Authorization": f"Bearer {token}", "Content-Type": ctype})
    with urllib.request.urlopen(req, timeout=120) as resp:
        return json.loads(resp.read() or b"null")


def chat_form(model, text, files=None):
    u, a = str(uuid.uuid4()), str(uuid.uuid4())
    now = int(time.time())
    user_msg = {"id": u, "parentId": None, "childrenIds": [a], "role": "user", "content": text, "timestamp": now, "models": [model], "files": files or []}
    bot_msg = {"id": a, "parentId": u, "childrenIds": [], "role": "assistant", "content": "reply " + text, "model": model, "timestamp": now, "done": True}
    chat = {"title": "title " + text, "models": [model], "history": {"currentId": a, "messages": {u: user_msg, a: bot_msg}}, "messages": [user_msg, bot_msg]}
    return {"chat": chat}, u, a


async def main():
    user = await Users.get_user_by_email(EMAIL)
    if not user:
        user = await Auths.insert_new_auth(EMAIL, await get_password_hash(str(uuid.uuid4())), "Purge Test", role="user")
    auth, _, _ = await Auths.get_auth_user_session(user.id, None)
    token = create_token({"id": user.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=10))  # leak-check: ok

    boundary = uuid.uuid4().hex
    body = (f"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{MARK}.txt\"\r\nContent-Type: text/plain\r\n\r\n"
            f"secret document {MARK} " * 3 + f"\r\n--{boundary}--\r\n").encode()
    f = call(token, "POST", "/files/?process_in_background=false", raw=body, ctype=f"multipart/form-data; boundary={boundary}")
    files = [{"type": "file", "id": f["id"], "file": {"id": f["id"]}, "name": f["filename"]}]

    form, u, _ = chat_form(UNCENSORED, MARK + " old uncensored", files)
    old = call(token, "POST", "/chats/new", form)
    await Chats.insert_chat_files(old["id"], u, [f["id"]], user.id)
    call(token, "POST", f"/chats/{old['id']}/tags", {"name": MARK.lower() + "tag"})
    call(token, "POST", "/evaluations/feedback", {"type": "rating", "data": {"rating": 1, "model_id": UNCENSORED},
                                                   "meta": {"chat_id": old["id"], "message_id": u}, "snapshot": {"chat": {"note": MARK + " snapshot"}}})
    fresh = call(token, "POST", "/chats/new", chat_form(UNCENSORED, "fresh uncensored")[0])
    main_chat = call(token, "POST", "/chats/new", chat_form("qwen4-35b-a3b", "old main")[0])
    archived = call(token, "POST", "/chats/new", chat_form(UNCENSORED, MARK + " old archived")[0])
    call(token, "POST", f"/chats/{archived['id']}/archive")
    pinned = call(token, "POST", "/chats/new", chat_form(UNCENSORED, KEEP + " old pinned")[0])
    call(token, "POST", f"/chats/{pinned['id']}/pin")
    unpinned = call(token, "POST", "/chats/new", chat_form(UNCENSORED, MARK + " old unpinned")[0])
    call(token, "POST", f"/chats/{unpinned['id']}/pin")
    call(token, "POST", f"/chats/{unpinned['id']}/pin")

    aged = int(time.time()) - 8 * 86400
    db = sqlite3.connect("/app/backend/data/webui.db", timeout=60)
    for cid in (old["id"], main_chat["id"], archived["id"], pinned["id"], unpinned["id"]):
        db.execute("update chat set created_at = ?, updated_at = ? where id = ?", (aged, aged, cid))
        db.execute("update chat_message set created_at = ?, updated_at = ? where chat_id = ?", (aged, aged, cid))
    db.commit()
    print(json.dumps({"user": user.id, "old": old["id"], "fresh": fresh["id"], "main": main_chat["id"], "archived": archived["id"], "pinned": pinned["id"], "unpinned": unpinned["id"], "file": f["id"], "path": f.get("path"), "mark": MARK}))


asyncio.run(main())
