# Runs inside the open-webui container (stdin of `docker exec -i -w /app/backend -e PYTHONPATH=/app/backend open-webui python -`): turns the users' voice permissions (speech to text, text to speech, call) off through the admin API, so no browser speech engine (Google, Apple) gets audio or text. Prints only the permission values.
import asyncio
import json
import urllib.request
from datetime import timedelta

from open_webui.models.auths import Auths
from open_webui.models.users import Users
from open_webui.utils.auth import create_token

URL = "http://127.0.0.1:8080/api/v1/users/default/permissions"
VOICE = ("stt", "tts", "call")


def call(token, method, data=None):
    req = urllib.request.Request(URL, method=method, data=json.dumps(data).encode() if data is not None else None,
                                 headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read())


async def main():
    admin = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(admin.id, None)
    token = create_token({"id": admin.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=5))  # leak-check: ok
    perms = call(token, "GET")
    print("before", {k: perms["chat"].get(k) for k in VOICE})
    for k in VOICE:
        perms["chat"][k] = False
    call(token, "POST", perms)
    perms = call(token, "GET")
    print("after ", {k: perms["chat"].get(k) for k in VOICE})


asyncio.run(main())
