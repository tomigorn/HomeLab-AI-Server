# Runs inside the open-webui container: creates or updates a function through Open WebUI's own REST API and makes it active and global.
# Usage: python install.py <id> <file> [local|tool]   (local = active but not global, e.g. an action assigned to one model by assign_action.py; tool = a tool, readable by every user)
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
TOOLS = "http://127.0.0.1:8080/api/v1/tools"
EVERYONE_READS = [{"principal_type": "user", "principal_id": "*", "permission": "read"}]


def call(token, method, path, data=None, base=BASE):
    req = urllib.request.Request(
        base + path,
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


async def tool(token, tid, path):
    content = open(path).read()
    meta = dict(re.findall(r"^(title|description): (.+)$", content.split('"""')[1], re.M))
    form = {"id": tid, "name": meta["title"], "content": content, "meta": {"description": meta["description"]}, "access_grants": EVERYONE_READS}
    if call(token, "GET", f"/id/{tid}", base=TOOLS) is None:
        call(token, "POST", "/create", form, base=TOOLS)
        print("created tool", tid)
    else:
        call(token, "POST", f"/id/{tid}/update", form, base=TOOLS)
        print("updated tool", tid)
    call(token, "POST", f"/id/{tid}/access/update", {"access_grants": EVERYONE_READS}, base=TOOLS)
    t = call(token, "GET", f"/id/{tid}", base=TOOLS)
    if t.get("is_active") is False:
        call(token, "POST", f"/id/{tid}/toggle", base=TOOLS)
        t = call(token, "GET", f"/id/{tid}", base=TOOLS)
    grants = [(g["principal_type"], g["principal_id"], g["permission"]) for g in t.get("access_grants") or []]
    print("active", t.get("is_active"), "grants", grants)


async def main(fid, path, local=False, kind="function"):
    admin = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(admin.id, None)
    token = create_token({"id": admin.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=5))  # leak-check: ok
    if kind == "tool":
        return await tool(token, fid, path)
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


asyncio.run(main(sys.argv[1], sys.argv[2], sys.argv[3:] == ["local"], "tool" if sys.argv[3:] == ["tool"] else "function"))
