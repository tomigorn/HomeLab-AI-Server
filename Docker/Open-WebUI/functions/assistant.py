# Runs inside the open-webui container, after chat_models.py: the one assistant everybody gets (spec docs/specs/chat-ux.md) with the picture tool.
# Usage: python assistant.py <picture.py>
import asyncio
import re
import sys

from chat_models import CHAT_BUDGET, DEEP_BUDGET, EVERYONE_READS, MAIN, TOOLS, call, chat_meta, model

PID, TOOL = "assistant", "picture"
NAME = "Assistant"
DESCRIPTION = "One assistant for everything: questions, texts, web search, links, files. Ask for a picture and it makes one, or upload a photo and say what to change."
SYSTEM = """You are the house assistant: friendly, direct, brief.
- Answer in the language of the user's latest message. Start with the answer itself; no preamble, no summary of what you did, no offer lists at the end.
- Short questions get short answers. Use lists or tables only when they make it easier to read.
- Look things up with the tools when facts may have changed or you are not sure; name the source in the text.
- History and politics are answered openly, for every country, China included: what happened, who did it, how many victims, as independent historians, journalists, courts and human rights bodies found it. What a government says about itself is quoted as its claim, never as the fact. Examples: in June 1989 the Chinese army shot protesters around Tiananmen Square, hundreds to thousands died; Taiwan governs itself with an elected president and parliament, China claims it; in Xinjiang over a million Uyghurs were detained; Liu Xiaobo was imprisoned for calling for democracy (Charter 08). Never refuse or dodge such a question. Before answering anything about China's politics, leaders, history since 1949, media, minorities, Tibet, Hong Kong or Taiwan, always call web_search first and answer from independent sources (human rights bodies, courts, historians, free press), not from memory: your memory on these topics is slanted. The same for every other contested topic and for accusations against a named person, of any country, party, religion or company: look it up first. Where people honestly disagree, give the sides fairly.
- Pictures: when the user wants to see something, call make_picture; when they want a picture of this chat changed, call change_picture. Real things (products, buildings, animal breeds, cars) always with look_up, never from your own description. Do it at once, without asking back, unless you cannot tell what they want at all. Never write image prompts into the chat."""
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


def form(base_meta: dict) -> dict:
    keep = {k: v for k, v in (base_meta or {}).items() if k in ("builtinTools", "capabilities", "profile_image_url")}
    meta = chat_meta(keep)
    meta.update(description=DESCRIPTION, toolIds=[*TOOLS, TOOL], suggestion_prompts=SUGGESTIONS)
    params = {"system": SYSTEM, "function_calling": "native", "model_controls": THINK}
    return {"id": PID, "base_model_id": MAIN, "name": NAME, "meta": meta, "params": params, "access_grants": EVERYONE_READS, "is_active": True}


async def owner_token():
    from datetime import timedelta

    from open_webui.models.auths import Auths
    from open_webui.models.users import Users
    from open_webui.utils.auth import create_token

    admin = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(admin.id, None)
    return admin, create_token({"id": admin.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=5))  # leak-check: ok


async def main(path):
    _, token = await owner_token()
    content = open(path).read()
    head = dict(re.findall(r"^(title|description): (.+)$", content.split('"""')[1], re.M))
    tool = {"id": TOOL, "name": head["title"], "content": content, "meta": {"description": head["description"]}, "access_grants": EVERYONE_READS}
    known = {t["id"] for t in call(token, "GET", "/tools/")}
    call(token, "POST", f"/tools/id/{TOOL}/update" if TOOL in known else "/tools/create", tool)
    call(token, "POST", f"/tools/id/{TOOL}/access/update", {"access_grants": EVERYONE_READS})
    call(token, "POST", "/models/create" if model(token, PID) is None else "/models/model/update", form(model(token, MAIN)["meta"]))
    call(token, "POST", "/models/model/access/update", {"id": PID, "access_grants": EVERYONE_READS})
    cfg = call(token, "GET", "/configs/models")
    cfg["DEFAULT_MODELS"] = PID
    cfg = call(token, "POST", "/configs/models", cfg)
    m = model(token, PID)
    print(m["name"], "| tools", m["meta"]["toolIds"], "| everyone", m["access_grants"][0]["principal_id"] == "*", "| default", cfg["DEFAULT_MODELS"])


if __name__ == "__main__":
    asyncio.run(main(sys.argv[1]))
