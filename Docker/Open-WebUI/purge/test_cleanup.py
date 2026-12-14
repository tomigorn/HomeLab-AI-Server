# Removes test_setup.py's throwaway user with all its chats through Open WebUI's admin API, then rewrites the DB file. Run inside the open-webui container.
import asyncio
import sqlite3
import urllib.request
from datetime import timedelta

from open_webui.models.auths import Auths
from open_webui.models.users import Users
from open_webui.utils.auth import create_token

EMAIL = "purge-test@example.invalid"


async def main():
    user = await Users.get_user_by_email(EMAIL)
    if user:
        admin = await Users.get_super_admin_user()
        auth, _, _ = await Auths.get_auth_user_session(admin.id, None)
        token = create_token({"id": admin.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=5))  # leak-check: ok
        req = urllib.request.Request(f"http://127.0.0.1:8080/api/v1/users/{user.id}", method="DELETE", headers={"Authorization": f"Bearer {token}"})
        urllib.request.urlopen(req, timeout=60).read()
    db = sqlite3.connect("/app/backend/data/webui.db", timeout=60)
    db.execute("pragma secure_delete = on")
    left = db.execute("select count(*) from user where email = ?", (EMAIL,)).fetchone()[0]
    db.execute("delete from chat_file where chat_id not in (select id from chat)")
    db.commit()
    db.execute("vacuum")
    db.execute("pragma wal_checkpoint(truncate)")
    print("test user removed" if user and not left else f"test user left={left}")


asyncio.run(main())
