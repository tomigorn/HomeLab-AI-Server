# Runs inside the open-webui container: a throwaway plain account for the browser test. python tester.py on|off     on prints its session token
import asyncio
import sys
import uuid
from datetime import timedelta

EMAIL = "picture-test@example.com"


async def main(cmd):
    from open_webui.models.auths import Auths
    from open_webui.models.chats import Chats
    from open_webui.models.users import Users
    from open_webui.utils.auth import create_token, get_password_hash

    user = await Users.get_user_by_email(EMAIL)
    if cmd == "on":
        if user is None:
            user = await Auths.insert_new_auth(EMAIL, await get_password_hash(str(uuid.uuid4())), "Picture Test", role="user")
        auth, _, _ = await Auths.get_auth_user_session(user.id, None)
        print("TOKEN", create_token({"id": user.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(hours=3)))  # leak-check: ok
    elif user is not None:
        await Chats.delete_chats_by_user_id(user.id)
        await Auths.delete_auth_by_id(user.id)
        print("throwaway account deleted")


asyncio.run(main(sys.argv[1]))
