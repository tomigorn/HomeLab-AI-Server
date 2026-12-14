# Runs inside the open-webui container: sets the action functions in one model's meta.actionIds, in the given order (idempotent; removes pin_chat), through Open WebUI's own API.
# Usage: python assign_action.py <model id> <function id> [<function id> ...]
import asyncio
import json
import sys
import urllib.parse
import urllib.request
from datetime import timedelta

from open_webui.models.auths import Auths
from open_webui.models.users import Users
from open_webui.utils.auth import create_token

API = "http://127.0.0.1:8080/api/v1/models/model"


def call(token, method, url, data=None):
    req = urllib.request.Request(url, method=method, data=json.dumps(data).encode() if data is not None else None, headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
    with urllib.request.urlopen(req) as resp:
        return json.loads(resp.read() or b"null")


async def main(model_id, fids):
    admin = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(admin.id, None)
    token = create_token({"id": admin.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=5))  # leak-check: ok
    model = call(token, "GET", API + "?id=" + urllib.parse.quote(model_id))
    ids = model["meta"].get("actionIds") or []
    new = [i for i in ids if i not in fids and i != "pin_chat"] + fids
    if new != ids:
        model["meta"]["actionIds"] = new
        call(token, "POST", API + "/update", model)
    model = call(token, "GET", API + "?id=" + urllib.parse.quote(model_id))
    print(model_id, "actionIds", model["meta"].get("actionIds"))


asyncio.run(main(sys.argv[1], sys.argv[2:]))
