# Privacy check on the live Open WebUI, run inside the container (stdin of `docker exec -i open-webui python -`): two throwaway users and the admin try to reach each other's chats, files and activity; then the users are removed. Never loads a model.
import asyncio
import json
import time
import urllib.error
import urllib.request
import uuid
from datetime import timedelta

from open_webui.models.auths import Auths
from open_webui.models.users import Users
from open_webui.utils.auth import create_token, get_password_hash

API = "http://127.0.0.1:8080"
UNCENSORED = "qwen4-35b-a3b-uncensored"


def call(token, method, path, data=None, raw=None, ctype="application/json"):
    body = raw if raw is not None else (json.dumps(data).encode() if data is not None else None)
    req = urllib.request.Request(API + path, method=method, data=body, headers={"Authorization": f"Bearer {token}", "Content-Type": ctype})
    try:
        with urllib.request.urlopen(req, timeout=60) as resp:
            raw = resp.read() or b"null"
            try:
                return resp.status, json.loads(raw)
            except ValueError:
                return resp.status, raw.decode(errors="replace")
    except urllib.error.HTTPError as e:
        return e.code, None


async def token(user):
    auth, _, _ = await Auths.get_auth_user_session(user.id, None)
    return create_token({"id": user.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=10))  # leak-check: ok


async def user(email):
    u = await Users.get_user_by_email(email) or await Auths.insert_new_auth(email, await get_password_hash(str(uuid.uuid4())), email.split("@")[0], role="user")
    return u, await token(u)


def denied(status, body, needle):
    return status >= 400 or needle not in json.dumps(body)


async def main():
    a, ta = await user("privacy-a@example.invalid")
    b, tb = await user("privacy-b@example.invalid")
    admin = await Users.get_super_admin_user()
    tadm = await token(admin)
    mark = "privmark-" + uuid.uuid4().hex[:8]
    m = {"id": "m1", "role": "user", "content": mark, "timestamp": int(time.time()), "parentId": None, "childrenIds": []}
    _, chat = call(ta, "POST", "/api/v1/chats/new", {"chat": {"title": mark, "models": ["qwen4-35b-a3b"], "history": {"currentId": "m1", "messages": {"m1": m}}, "messages": [m]}})
    boundary = uuid.uuid4().hex
    body = f"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{mark}.txt\"\r\nContent-Type: text/plain\r\n\r\n{mark}\r\n--{boundary}--\r\n".encode()
    _, f = call(ta, "POST", "/api/v1/files/?process=false", raw=body, ctype=f"multipart/form-data; boundary={boundary}")
    cid, fid = chat["id"], f["id"]

    checks, known = {}, {}
    for who, t in (("user B", tb), ("admin", tadm)):
        for path in (f"/api/v1/chats/{cid}", "/api/v1/chats/", f"/api/v1/chats/search?text={mark}", f"/api/v1/chats/list/user/{a.id}",
                     "/api/v1/chats/all/db", "/api/v1/chats/all", "/api/v1/files/", f"/api/v1/files/search?filename=*{mark}*",
                     "/api/v1/analytics/messages", f"/api/v1/analytics/sessions", "/api/v1/evaluations/feedbacks/all/export",
                     "/api/v1/notes/", "/api/v1/channels/", "/api/v1/utils/db/download"):
            checks[f"{who} GET {path.split('?')[0].replace(cid, '<chat>').replace(a.id, '<user>')}"] = denied(*call(t, "GET", path), mark)
    checks["user B GET /activity (people)"] = denied(*call(tb, "GET", "/api/v1/activity/?actor=people&limit=50"), mark)
    known["user B GET /users/search (name, email of every user)"] = denied(*call(tb, "GET", "/api/v1/users/search?query=privacy-a"), a.id)
    checks["user B GET /users/all"] = denied(*call(tb, "GET", "/api/v1/users/all"), a.id)
    known["user B GET /users/<user>/info (name, email, groups of a known id)"] = denied(*call(tb, "GET", f"/api/v1/users/{a.id}/info"), a.id)
    _, perms = call(tb, "GET", "/api/v1/users/permissions")
    for k in ("stt", "tts", "call"):
        checks[f"voice permission chat.{k} off"] = ((perms or {}).get("chat") or {}).get(k) is False
    checks["user B GET /files/<file>/content"] = denied(*call(tb, "GET", f"/api/v1/files/{fid}"), mark)
    checks["owner reads own chat"] = not denied(*call(ta, "GET", f"/api/v1/chats/{cid}"), mark)
    _, models = call(tb, "GET", "/api/models")
    checks["user sees uncensored model"] = UNCENSORED in [x["id"] for x in (models or {}).get("data", [])]
    _, cfg = call(tb, "GET", "/api/config")
    feats = (cfg or {}).get("features", {})
    for k in ("enable_message_rating", "enable_user_status", "enable_channels", "enable_notes", "enable_community_sharing", "enable_admin_chat_access", "enable_admin_export"):
        checks[f"config {k} off"] = feats.get(k) is False
    checks["uncensored banner"] = any(x.get("id") == "uncensored-7d-pin" for x in (cfg or {}).get("banners") or call(tb, "GET", "/api/v1/configs/banners")[1] or [])

    call(ta, "DELETE", f"/api/v1/files/{fid}")
    for u in (a, b):
        call(tadm, "DELETE", f"/api/v1/users/{u.id}")
    for name, ok in checks.items():
        print("ok  " if ok else "FAIL", name)
    for name, ok in known.items():
        print("ok  " if ok else "WARN", name)


asyncio.run(main())
