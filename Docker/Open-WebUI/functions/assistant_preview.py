# Runs inside the open-webui container: the preview of the one-assistant chat (spec docs/specs/chat-ux.md), only for the owner. Nothing changes for other users.
# Usage: python assistant_preview.py install <picture.py> <skills dir> | share <mail address> | unshare | remove
#   share: read access for one more account (browser test as the canary); unshare takes it back
import asyncio
import re
import sys

from chat_models import CHAT_BUDGET, DEEP_BUDGET, MAIN, TOOLS, call, chat_meta, model

PID, TOOL = "assistant-preview", "picture"
NAME = "Assistant (preview)"
DESCRIPTION = "Preview of the new chat: one assistant for everything. Ask for a picture and it makes one; say what to change and it changes it."
SYSTEM = """You are the house assistant: friendly, direct, brief.
- Answer in the language of the user's latest message. Start with the answer itself; no preamble, no summary of what you did, no offer lists at the end.
- Short questions get short answers. Use lists or tables only when they make it easier to read.
- Look things up with the tools when facts may have changed or you are not sure; name the source in the text.
- Pictures: when the user wants to see something, call make_picture; when they want a picture of this chat changed, call change_picture. Do it at once, without asking back, unless you cannot tell what they want at all. Never write image prompts into the chat."""
# Built-in model control: a menu at the message box, no own code
THINK = {
    "thinking": {
        "label": "Thinking",
        "default": "normal",
        "options": {
            "normal": {"label": "Normal", "params": {"reasoning_budget_tokens": CHAT_BUDGET}},  # leak-check: ok
            "longer": {"label": "Think longer", "params": {"reasoning_budget_tokens": DEEP_BUDGET}},  # leak-check: ok
        },
    }
}
SUGGESTIONS = [
    {"title": ["Explain something", "in simple words"], "content": "Explain in simple words how a heat pump works."},
    {"title": ["Look something up", "with sources"], "content": "What is new in the latest Home Assistant release? With sources."},
    {"title": ["Make a picture", "just describe it"], "content": "Draw a fox in the snow at sunrise, wide."},
    {"title": ["Write a text", "e-mail, card, letter"], "content": "Write a short, friendly e-mail: I have to move our dinner from Friday to Sunday."},
]


def form(base_meta: dict, grants: list) -> dict:
    keep = {k: v for k, v in (base_meta or {}).items() if k in ("builtinTools", "capabilities", "profile_image_url")}
    meta = chat_meta(keep)
    meta.update(description=DESCRIPTION, toolIds=[*TOOLS, TOOL], suggestion_prompts=SUGGESTIONS)
    params = {"system": SYSTEM, "function_calling": "native", "model_controls": THINK}
    return {"id": PID, "base_model_id": MAIN, "name": NAME, "meta": meta, "params": params, "access_grants": grants, "is_active": True}


def readers(*user_ids: str) -> list:
    return [{"principal_type": "user", "principal_id": u, "permission": "read"} for u in user_ids]


async def owner_token():
    from datetime import timedelta

    from open_webui.models.auths import Auths
    from open_webui.models.users import Users
    from open_webui.utils.auth import create_token

    admin = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(admin.id, None)
    return admin, create_token({"id": admin.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=5))  # leak-check: ok


def access(token, owner_id: str, *more: str):
    grants = readers(owner_id, *more)
    call(token, "POST", "/models/model/access/update", {"id": PID, "access_grants": grants})
    call(token, "POST", f"/tools/id/{TOOL}/access/update", {"access_grants": grants})
    return len(model(token, PID).get("access_grants") or []), len(call(token, "GET", f"/tools/id/{TOOL}").get("access_grants") or [])


async def main(cmd, *args):
    admin, token = await owner_token()
    if cmd == "install":
        content = open(args[0]).read()
        head = dict(re.findall(r"^(title|description): (.+)$", content.split('"""')[1], re.M))
        tool = {"id": TOOL, "name": head["title"], "content": content, "meta": {"description": head["description"]}, "access_grants": readers(admin.id)}
        known = {t["id"] for t in call(token, "GET", "/tools/")}
        call(token, "POST", f"/tools/id/{TOOL}/update" if TOOL in known else "/tools/create", tool)
        f = form(model(token, MAIN)["meta"], readers(admin.id))
        call(token, "POST", "/models/create" if model(token, PID) is None else "/models/model/update", f)
        print("readers (model, tool):", access(token, admin.id))
        m = model(token, PID)
        print(m["name"], "| tools", m["meta"]["toolIds"], "| control", list(m["params"]["model_controls"]["thinking"]["options"]), "| active", m["is_active"])
    elif cmd == "share":
        from open_webui.models.users import Users

        user = await Users.get_user_by_email(args[0])
        if user is None:
            raise SystemExit("no such account")
        print("readers (model, tool):", access(token, admin.id, user.id))
    elif cmd == "unshare":
        print("readers (model, tool):", access(token, admin.id))
    elif cmd == "remove":
        call(token, "POST", "/models/model/delete", {"id": PID})
        call(token, "DELETE", f"/tools/id/{TOOL}/delete")
        print("removed")
    else:
        raise SystemExit("usage: assistant_preview.py install <picture.py> | share <mail address> | unshare | remove")


if __name__ == "__main__":
    asyncio.run(main(*sys.argv[1:]))
