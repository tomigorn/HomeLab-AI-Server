# Manual delete test, run inside the open-webui container: the throwaway user creates a main-model chat with a file, tag and feedback, then deletes it through the API like the sidebar's Delete does. Prints the ids for test_check.py.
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
MARK = "DELMARK" + "-7f3a9c"


def call(token, method, path, data=None, raw=None, ctype="application/json"):
    body = raw if raw is not None else (json.dumps(data).encode() if data is not None else None)
    req = urllib.request.Request(API + path, method=method, data=body, headers={"Authorization": f"Bearer {token}", "Content-Type": ctype})
    with urllib.request.urlopen(req, timeout=120) as resp:
        return json.loads(resp.read() or b"null")


def chat_form(model, text, files):
    u, a = str(uuid.uuid4()), str(uuid.uuid4())
    now = int(time.time())
    user_msg = {"id": u, "parentId": None, "childrenIds": [a], "role": "user", "content": text, "timestamp": now, "models": [model], "files": files}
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
            f"private document {MARK} " * 3 + f"\r\n--{boundary}--\r\n").encode()
    f = call(token, "POST", "/files/?process_in_background=false", raw=body, ctype=f"multipart/form-data; boundary={boundary}")
    files = [{"type": "file", "id": f["id"], "file": {"id": f["id"]}, "name": f["filename"]}]
    form, u, _ = chat_form("qwen4-35b-a3b", MARK + " deleted by hand", files)
    chat = call(token, "POST", "/chats/new", form)
    await Chats.insert_chat_files(chat["id"], u, [f["id"]], user.id)
    call(token, "POST", f"/chats/{chat['id']}/tags", {"name": MARK.lower() + "tag"})
    call(token, "POST", "/evaluations/feedback", {"type": "rating", "data": {"rating": 1, "model_id": "qwen4-35b-a3b"},
                                                   "meta": {"chat_id": chat["id"], "message_id": u}, "snapshot": {"chat": {"note": MARK + " snapshot"}}})
    db = sqlite3.connect("file:/app/backend/data/webui.db?mode=ro", uri=True)
    assert db.execute("select count(*) from chat_message where chat_id = ?", (chat["id"],)).fetchone()[0] > 0
    assert call(token, "DELETE", f"/chats/{chat['id']}") is True
    print(json.dumps({"user": user.id, "deleted": chat["id"], "file": f["id"], "path": f.get("path"), "mark": MARK}))


asyncio.run(main())
