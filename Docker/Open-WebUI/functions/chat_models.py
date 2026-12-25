# Runs inside the open-webui container: the default chat setup through Open WebUI's own API, idempotent (spec docs/specs/default-chat.md).
# Skills from skills/*.md (read by everyone); main and uncensored: short thinking, the tools, the skills, native function calling, every built-in tool off;
# the presets Qwen4 Deep and Qwen4 Code on the same weights; the router models nobody picks in the chat switched off (the API keeps them); the defaults for future models (tools and skills; the filters are global).
# Usage: python chat_models.py <skills dir>
import asyncio
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request

API = "http://127.0.0.1:8080/api/v1"
MAIN, UNCENSORED = "qwen4-35b-a3b", "qwen4-35b-a3b-uncensored"
TOOLS = ["web_search", "read_link", "everyday", "picture", "law"]
SKILLS = ["web-research", "explain-learn", "writing-email", "code-helper"]
EVERYONE_READS = [{"principal_type": "user", "principal_id": "*", "permission": "read"}]
# thinking cap per answer in tokens (llama.cpp reasoning_budget_tokens); chat budget chosen by scripts/bench/chat-budget (2026-12-16)
CHAT_BUDGET = 1024
DEEP_BUDGET = 8192
CODE_BUDGET = 8192
CODE_PROMPT = """You are a careful senior software engineer.
- Restate the goal in one line and list your assumptions.
- Give complete, runnable code: no placeholders, no "...". Several files: one block per file with its path as a heading.
- Add tests and the command that runs them.
- Prefer the standard library and the style of the code you are given.
- For a larger project: a short plan first, then build it step by step; say when a step needs the user's computer (VS Code / OpenCode)."""
PRESETS = {
    "qwen4-deep": dict(
        name="Qwen4 Deep",
        description="Same Qwen4, thinks up to 8,192 tokens: for hard questions, math and tricky logic. Slower.",
        budget=DEEP_BUDGET,
        system=None,
    ),
    "qwen4-code": dict(
        name="Qwen4 Code",
        description="Same Qwen4 for coding: complete code with tests, thinks longer. Bigger projects: VS Code / OpenCode (wiki: AI coding).",
        budget=CODE_BUDGET,
        system=CODE_PROMPT,
    ),
}

MAIN_DESCRIPTION = "The everyday model: quick answers, web search, reads links and pictures. Start here."
# short enough for the button at the message box on a phone
UNCENSORED_NAME = "Uncensored chat"
UNCENSORED_DESCRIPTION = "Uncensored chat. Deleted 7 days after the last message unless 📌 Keep."
NOT_IN_CHAT = {
    "qwen3.8-flash-next": "Not for the chat: the planner of the coding tools, reached through the API.",
    "laguna-s-2.1": "Not for the chat: tested, not used.",
}

# the default model is set on the server for everyone (DEFAULT_MODELS); admins see the button regardless, custom.css hides it for them
HIDDEN_CONTROLS = {"models.set_default": False}

# In existing chats they keep working, new chats start with the assistant (assistant.py)
HIDDEN = (MAIN, "qwen4-deep", "qwen4-code")


# web_search False only takes the switch out of the "+" menu; the web_search tool is in TOOLS and always on
def chat_meta(meta: dict | None) -> dict:
    meta = dict(meta or {})
    meta["toolIds"] = list(TOOLS)
    meta["skillIds"] = list(SKILLS)
    meta["capabilities"] = {**(meta.get("capabilities") or {}), "builtin_tools": False, "web_search": False}
    meta["builtinTools"] = {k: False for k in (meta.get("builtinTools") or {})}
    return meta


def chat_params(params: dict | None, budget: int) -> dict:
    params = dict(params or {})
    params["function_calling"] = "native"
    params["custom_params"] = {**(params.get("custom_params") or {}), "reasoning_budget_tokens": budget}  # leak-check: ok
    return params


def preset_form(pid: str, base_meta: dict) -> dict:
    p = PRESETS[pid]
    meta = chat_meta({k: v for k, v in (base_meta or {}).items() if k in ("builtinTools", "capabilities", "profile_image_url")})
    meta["description"] = p["description"]
    meta["hidden"] = pid in HIDDEN
    params = chat_params({}, p["budget"])
    if p["system"]:
        params["system"] = p["system"]
    return {"id": pid, "base_model_id": MAIN, "name": p["name"], "meta": meta, "params": params, "access_grants": EVERYONE_READS, "is_active": True}


def off_form(mid: str) -> dict:
    return {"id": mid, "base_model_id": None, "name": mid, "meta": {"description": NOT_IN_CHAT[mid]}, "params": {}, "access_grants": [], "is_active": False}


def read_skill(path: str) -> tuple[str, str, str]:
    text = open(path).read()
    _, head, body = text.split("---", 2)
    fields = dict(line.split(": ", 1) for line in head.strip().splitlines())
    return fields["name"], fields["description"], body.strip()


def call(token, method, path, data=None):
    req = urllib.request.Request(API + path, method=method, data=json.dumps(data).encode() if data is not None else None, headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req) as resp:
            return json.loads(resp.read() or b"null")
    except urllib.error.HTTPError as e:
        if e.code == 404 and method == "GET":
            return None
        raise SystemExit(f"{method} {path}: {e.code} {e.read().decode()[:300]}")


def model(token, mid):
    return call(token, "GET", "/models/model?id=" + urllib.parse.quote(mid))


async def main(skills_dir):
    from datetime import timedelta

    from open_webui.models.auths import Auths
    from open_webui.models.users import Users
    from open_webui.utils.auth import create_token

    admin = await Users.get_super_admin_user()
    auth, _, _ = await Auths.get_auth_user_session(admin.id, None)
    token = create_token({"id": admin.id, "typ": "session", "session_stamp": auth.session_stamp}, timedelta(minutes=5))  # leak-check: ok

    for sid in SKILLS:
        name, description, content = read_skill(os.path.join(skills_dir, sid + ".md"))
        form = {"id": sid, "name": name, "description": description, "content": content, "is_active": True}
        if call(token, "GET", f"/skills/id/{sid}") is None:
            call(token, "POST", "/skills/create", {**form, "access_grants": EVERYONE_READS})
        else:
            call(token, "POST", f"/skills/id/{sid}/update", form)
        call(token, "POST", f"/skills/id/{sid}/access/update", {"access_grants": EVERYONE_READS})
        s = call(token, "GET", f"/skills/id/{sid}")
        print("skill", sid, "active", s.get("is_active"), "words", len(content.split()))

    for mid in (MAIN, UNCENSORED):
        m = model(token, mid)
        m["meta"], m["params"] = chat_meta(m["meta"]), chat_params(m.get("params"), CHAT_BUDGET)
        if mid == MAIN:
            m["meta"]["description"] = MAIN_DESCRIPTION
            m["meta"]["hidden"] = MAIN in HIDDEN
        else:
            m["name"] = UNCENSORED_NAME
            m["meta"]["description"] = UNCENSORED_DESCRIPTION
        call(token, "POST", "/models/model/update", m)
        m = model(token, mid)
        print(mid, "tools", m["meta"]["toolIds"], "skills", m["meta"]["skillIds"], "params", m["params"])

    base_meta = model(token, MAIN)["meta"]
    for pid in PRESETS:
        form = preset_form(pid, base_meta)
        if model(token, pid) is None:
            call(token, "POST", "/models/create", form)
        else:
            call(token, "POST", "/models/model/update", form)
        call(token, "POST", "/models/model/access/update", {"id": pid, "access_grants": EVERYONE_READS})
        m = model(token, pid)
        print(pid, m["name"], "base", m["base_model_id"], "active", m["is_active"], "budget", m["params"]["custom_params"]["reasoning_budget_tokens"], "tools", m["meta"]["toolIds"])

    for mid in NOT_IN_CHAT:
        call(token, "POST", "/models/create" if model(token, mid) is None else "/models/model/update", off_form(mid))
        print(mid, "active", model(token, mid)["is_active"])

    bare = [x["id"] for x in call(token, "GET", "/models/all") if x.get("is_active") and not (x.get("meta") or {}).get("description")]
    print("active models without a description:", bare or "none")

    seen = (call(token, "GET", "/configs/namespace/ui") or {})
    visibility = {**(seen.get("ui.visibility") or seen.get("visibility") or {}), **HIDDEN_CONTROLS}
    print("hidden controls:", [k for k, v in call(token, "POST", "/configs/interface/visibility", {"visibility": visibility})["visibility"].items() if not v])

    cfg = call(token, "GET", "/configs/models")
    cfg["DEFAULT_MODEL_METADATA"] = chat_meta(cfg.get("DEFAULT_MODEL_METADATA"))
    cfg["DEFAULT_MODEL_PARAMS"] = {**(cfg.get("DEFAULT_MODEL_PARAMS") or {}), "function_calling": "native"}
    cfg["MODEL_ORDER_LIST"] = ["assistant", UNCENSORED, "image-uncensored"]
    cfg = call(token, "POST", "/configs/models", cfg)
    d = cfg["DEFAULT_MODEL_METADATA"]
    print("defaults tools", d.get("toolIds"), "skills", d.get("skillIds"), "builtin on", [k for k, v in (d.get("builtinTools") or {}).items() if v], "order", cfg.get("MODEL_ORDER_LIST"))


if __name__ == "__main__":
    asyncio.run(main(sys.argv[1]))
