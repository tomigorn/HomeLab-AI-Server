# Runs inside the open-webui container: creates or updates a function through Open WebUI's own REST API and makes it active and global.
# Usage: python install.py <id> <file> [local]   (local = active but not global, e.g. an action assigned to one model by assign_action.py)
import asyncio
import json
import re
import sys
import urllib.request
from datetime import timedelta

from open_webui.models.auths import Auths
from open_webui.models.users import Users
from open_webui.utils.auth import create_token

BASE = "http://127.0.0.1:8080/api/v1/functions"


def call(token, method, path, data=None):
    req = urllib.request.Request(
        BASE + path,
        method=method,
        data=json.dumps(data).encode() if data is not None else None,
        headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(req) as resp:
            return json.loads(resp.read() or b"null")
    except urllib.error.HTTPError as e:
        if e.code == 404 or (e.code in (400, 401) and method == "GET"):
            return None
        raise SystemExit(f"{method} {path}: {e.code} {e.read().decode()[:300]}")


async def main(fid, path, local=False):
    admin = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(admin.id, None)
    token = create_token({"id": admin.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=5))  # leak-check: ok
    content = open(path).read()
    meta = dict(re.findall(r"^(title|description): (.+)$", content.split('"""')[1], re.M))
    form = {"id": fid, "name": meta["title"], "content": content, "meta": {"description": meta["description"]}}
    if call(token, "GET", f"/id/{fid}") is None:
        call(token, "POST", "/create", form)
        print("created", fid)
    else:
        call(token, "POST", f"/id/{fid}/update", form)
        print("updated", fid)
    fn = call(token, "GET", f"/id/{fid}")
    if not fn["is_active"]:
        call(token, "POST", f"/id/{fid}/toggle")
    if fn["is_global"] == local:
        call(token, "POST", f"/id/{fid}/toggle/global")
    fn = call(token, "GET", f"/id/{fid}")
    print("active", fn["is_active"], "global", fn["is_global"])


asyncio.run(main(sys.argv[1], sys.argv[2], sys.argv[3:] == ["local"]))
