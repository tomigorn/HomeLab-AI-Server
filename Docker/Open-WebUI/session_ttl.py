# Runs inside the open-webui container (stdin of `docker exec -i -w /app/backend -e PYTHONPATH=/app/backend open-webui python -`): sets the sign-in lifetime (auth.jwt_expiry, live DB value; compose JWT_EXPIRES_IN only seeds) through the admin API. Prints only the value. -e JWT=<value> to set another one (owner 2026-12-25: 14d; was 7d, before 12h).
import asyncio
import json
import os
import urllib.request
from datetime import timedelta

from open_webui.models.auths import Auths
from open_webui.models.users import Users
from open_webui.utils.auth import create_token

URL = "http://127.0.0.1:8080/api/v1/auths/admin/config"
WANT = os.environ.get("JWT", "14d")


def call(token, method, data=None):
    req = urllib.request.Request(URL, method=method, data=json.dumps(data).encode() if data is not None else None,
                                 headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read())


async def main():
    admin = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(admin.id, None)
    token = create_token({"id": admin.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=5))  # leak-check: ok
    cfg = call(token, "GET")
    print("before", cfg["JWT_EXPIRES_IN"])
    if cfg["JWT_EXPIRES_IN"] != WANT:
        cfg["JWT_EXPIRES_IN"] = WANT
        call(token, "POST", cfg)
        cfg = call(token, "GET")
    print("after ", cfg["JWT_EXPIRES_IN"])


asyncio.run(main())
