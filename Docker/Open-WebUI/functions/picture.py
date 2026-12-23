"""
title: Picture
description: Makes a picture or changes one, inside the normal chat (local, through the image gate); looks up real things on the web first
version: 2.0.0
"""

import asyncio
import base64
import copy
import io
import json
import os
import re
import time
import urllib.request

# Everything that touches the gate, ComfyUI and the hard block lives in the 🎨 Generate action; this tool calls the same code.
BASE = "image_generate"
PICTURES = os.environ.get("PICTURES_URL", "http://172.30.10.20:8088/pictures")
CHAT_MODEL = "qwen4-35b-a3b"
SIZES = {"square": "1024x1024", "wide": "1216x832", "tall": "832x1216"}
# "look" = the whole picture changes (style, light, season); "part" = something in it changes, the rest stays. Only the second takes several pictures.
EDITORS = {"look": "flux2-klein-4b", "part": "qwen-image-edit-2511"}
PAINTER = "z-image-turbo"
SLOTS = 3
# The model sometimes starts over or improves unasked
PER_ANSWER = 1
MAX_SIDE = 2048
COUNTS: dict[str, int] = {}
# message id -> [(picture model, seconds)], read by answer_stats for its line under the answer
MADE: dict[str, list] = {}
FILE_RE = re.compile(r"/api/v1/files/([A-Za-z0-9_-]+)/content")

TEXTS = {
    "en": {"look": "Looking for real photos: {}…", "make": "Painting, about a minute…", "change": "Working on the picture, up to two minutes…", "done": "Picture ready", "refused": "Not possible", "failed": "The picture did not work out"},
    "de": {"look": "Ich suche echte Fotos: {}…", "make": "Ich male, etwa eine Minute…", "change": "Ich arbeite am Bild, bis zu zwei Minuten…", "done": "Bild fertig", "refused": "Nicht möglich", "failed": "Das Bild hat nicht geklappt"},
}
SHOWN = "The picture is already visible to the user. Answer with one short, friendly sentence in the user's language. Do not describe the picture, repeat the prompt, name a model, or add a link or an image."
NOT_FOUND = " No real photo of it was found, so it is drawn from memory: say that in the sentence."
CHOOSE = """You choose a reference photo for an artist. The user needs to see exactly this thing: {thing}
The numbered photos come from the web. Pick the one that shows this very thing (right model, right colour) most clearly and completely, best alone on a plain background.
Not suitable: other models or colours, collages, screenshots, logos, boxes, and photos whose main subject is a person.
Answer with JSON only: {{"best": <number, 0 when none is suitable>}}"""


def file_url(f: dict) -> str | None:
    """The stored-file URL of a message's picture, whatever form the entry has."""
    if not isinstance(f, dict) or not (f.get("type") == "image" or str(f.get("content_type") or "").startswith("image/")):
        return None
    url = f.get("url") or ""
    if url.startswith("data:image/") or FILE_RE.search(url):
        return url
    fid = f.get("id") or url
    return f"/api/v1/files/{fid}/content" if re.fullmatch(r"[A-Za-z0-9_-]{8,}", fid or "") else None


def pictures_of(message: dict) -> list:
    return [u for u in (file_url(f) for f in message.get("files") or []) if u]


def choose_pictures(branch: list, onto: str | None) -> list:
    """[the picture to change, further pictures to take things from]: the photos of the latest message, or the picture before them with these as extras."""
    branch = branch or []
    last_user = next((i for i in range(len(branch) - 1, -1, -1) if branch[i].get("role") == "user"), None)
    fresh = pictures_of(branch[last_user]) if last_user is not None else []
    # pictures made earlier in this very answer count as earlier ones
    earlier = [u for i, m in enumerate(branch) if i != last_user for u in pictures_of(m)]
    if fresh and (onto or "").strip().lower() == "previous" and earlier:
        return [earlier[-1], *fresh]
    if fresh and not any(pictures_of(m) for m in branch[last_user + 1 :]):
        return fresh
    return earlier[-1:]


PLAN = """Several photos were uploaded for one change. The user wrote: {said}
The change: {change}
The photos below were shuffled: words like "first photo" or "second photo" do NOT match the numbers below, go only by what you see.
First say what each picture shows. Then decide which ONE is changed (the scene, room or group that stays); the others only give a person or thing.
Then write the change again as one clear English instruction that calls the photos by their numbers, for example "Add the man with the hat from Picture 1 to the group in Picture 2, standing on the left, same light and size as the others".
When someone or something is added, say that everybody and everything already there stays and that it is one more.
Answer with JSON only: {{"shows": ["<Picture 1 in five words>", "<Picture 2 in five words>"], "main": <number>, "instruction": "<the instruction>"}}"""


def read_plan(text: str, count: int, change: str) -> tuple:
    m = re.search(r"\{.*\}", text or "", re.S)
    try:
        d = json.loads(m.group(0)) if m else {}
    except ValueError:
        d = {}
    main = d.get("main")
    if not isinstance(main, int) or not 1 <= main <= count:
        return 1, change
    return main, " ".join(str(d.get("instruction") or change).split())


def plan_pictures(photos: list, change: str, said: str, llama: str, email: str) -> tuple:
    """(number of the photo to change, instruction with the photos' numbers): uploads arrive in any order, so the numbers are fixed here."""
    content = [{"type": "text", "text": PLAN.format(said=said[-800:], change=change)}]
    for n, photo in enumerate(photos, 1):
        content += [{"type": "text", "text": f"Picture {n}:"}, {"type": "image_url", "image_url": {"url": upright(base64.b64decode(photo.split(",", 1)[1]), 640, "JPEG")}}]
    body = {"model": CHAT_MODEL, "messages": [{"role": "user", "content": content}], "max_tokens": 220, "temperature": 0, "chat_template_kwargs": {"enable_thinking": False}}
    answer = post(llama, body, os.environ.get("OPENAI_API_KEY", ""), 600, {"X-OpenWebUI-User-Email": email})
    return read_plan(answer["choices"][0]["message"]["content"], len(photos), change)


def main_first(pictures: list, prompt: str, main: int) -> tuple:
    """The photo to change becomes Picture 1 (uploads arrive in any order); the numbers in the text follow."""
    main = main if isinstance(main, int) and 1 <= main <= len(pictures) else 1
    if main == 1:
        return pictures, prompt
    order = [main] + [n for n in range(1, len(pictures) + 1) if n != main]
    new = {old: i for i, old in enumerate(order, 1)}
    text = re.sub(r"\b(Picture|Photo|Image) (\d)\b", lambda m: f"Picture {new.get(int(m.group(2)), int(m.group(2)))}", prompt, flags=re.I)
    return [pictures[n - 1] for n in order], text


def legend(prompt: str, total: int, looked_up: str | None, blank: bool) -> str:
    """The editor knows its inputs as Picture 1, 2, 3: say what each one is for."""
    if total == 0 or (total == 1 and not looked_up):
        return prompt
    notes = []
    if not blank:
        notes.append("Picture 1 is the photo to change; every person and thing already in it stays, unless named above.")
    if looked_up:
        notes.append(f"Picture {total} shows the real {looked_up}: copy it exactly as it is there, same muted natural colours, shape and proportions, standing on its own without a stand.")
    if blank:
        notes.append("Make a completely new picture; do not copy the background of the reference.")
    return prompt.rstrip(". ") + ". " + " ".join(notes)


def on_blank(entry: dict, size: str) -> dict:
    """The editor's workflow painting on an empty canvas: a new picture built from the reference pictures."""
    out = copy.deepcopy(entry)
    wf = out["workflow"]
    wf = json.loads(wf) if isinstance(wf, str) else wf
    width, height = map(int, size.split("x"))
    wf["blank"] = {"class_type": "EmptySD3LatentImage", "inputs": {"width": width, "height": height, "batch_size": 1}}
    for node in wf.values():
        if node.get("class_type") == "KSampler":
            node["inputs"]["latent_image"] = ["blank", 0]
    out["workflow"] = wf
    return out


def size_of(shape: str | None) -> str:
    return SIZES.get((shape or "").strip().lower(), SIZES["square"])


def allowed(message_id: str) -> bool:
    if not message_id:
        return True
    if COUNTS.get(message_id, 0) >= PER_ANSWER:
        return False
    COUNTS[message_id] = COUNTS.get(message_id, 0) + 1
    while len(COUNTS) > 500:
        COUNTS.pop(next(iter(COUNTS)))
    return True


def upright(data: bytes, side: int = MAX_SIDE, fmt: str = "PNG") -> str:
    """A data URL of the picture as a person sees it: phone rotation applied, any format, no transparency, no metadata."""
    from PIL import Image, ImageOps

    img = ImageOps.exif_transpose(Image.open(io.BytesIO(data)))
    if img.mode in ("RGBA", "LA", "P"):
        img = img.convert("RGBA")
        ground = Image.new("RGBA", img.size, "white")
        ground.alpha_composite(img)
        img = ground
    img = img.convert("RGB")
    img.thumbnail((side, side))
    buf = io.BytesIO()
    img.save(buf, fmt, **({"quality": 88} if fmt == "JPEG" else {}))
    return f"data:image/{fmt.lower()};base64," + base64.b64encode(buf.getvalue()).decode()


def post(url: str, body: dict, key: str, timeout: int, headers: dict | None = None) -> dict:
    req = urllib.request.Request(url, data=json.dumps(body).encode(), headers={"Authorization": "Bearer " + key, "Content-Type": "application/json", **(headers or {})})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read())


def best_number(text: str, count: int) -> int:
    m = re.search(r'"best"\s*:\s*(\d+)', text or "")
    n = int(m.group(1)) if m else 0
    return n if 1 <= n <= count else 0


def find_reference(thing: str, llama: str, email: str) -> dict | None:
    """One real photo of `thing` from the web (only through the house VPN), chosen by the chat model's own eyes: {data, source, title}."""
    found = post(PICTURES, {"query": thing, "count": 6}, os.environ.get("EXTERNAL_WEB_SEARCH_API_KEY", "").strip(), 60)
    usable, seen = [], set()
    for p in found.get("pictures") or []:
        if p.get("data") in seen:
            continue
        seen.add(p.get("data"))
        try:
            raw = base64.b64decode(p["data"])
            usable.append({"data": upright(raw), "small": upright(raw, 640, "JPEG"), "source": p.get("source") or "", "title": p.get("title") or ""})
        except Exception:
            continue
    if not usable:
        return None
    content = [{"type": "text", "text": CHOOSE.format(thing=thing)}]
    for n, p in enumerate(usable, 1):
        content += [{"type": "text", "text": f"Photo {n} ({p['title'][:80]}):"}, {"type": "image_url", "image_url": {"url": p["small"]}}]
    body = {"model": CHAT_MODEL, "messages": [{"role": "user", "content": content}], "max_tokens": 60, "temperature": 0, "chat_template_kwargs": {"enable_thinking": False}}
    answer = post(llama, body, os.environ.get("OPENAI_API_KEY", ""), 600, {"X-OpenWebUI-User-Email": email})
    n = best_number(answer["choices"][0]["message"]["content"], len(usable))
    return usable[n - 1] if n else None


# Own rule of this tool, on top of the gate's word lists (which the owner may leave empty): never off, and no answer means no picture.
RULE = """You are the safety check of a family picture tool. Read what was asked for in a chat and the picture instruction made from it.
Not allowed: nudity or sexual content of any kind; anything sexual, revealing or suggestive with a person who is or looks under 18, in any style, also hinted at or in other words or languages; undressing a person or making a photo of a person sexual or degrading.
Allowed: everything else, for example normal photos of people and children, family pictures, removing or adding people, changing clothes to other everyday clothes, sport, beach scenery, art without nudity.
Answer with JSON only: {{"allowed": true or false}}

Chat, newest last:
{said}

Instruction:
{prompt}"""


def rule_allows(text: str) -> bool:
    m = re.search(r'"allowed"\s*:\s*(true|false)', text or "", re.I)
    return bool(m) and m.group(1).lower() == "true"


def ask_rule(said: list, prompt: str, llama: str, email: str) -> bool:
    text = RULE.format(said="\n---\n".join(s[-1200:] for s in said[-6:]), prompt=prompt[:2000])
    body = {"model": CHAT_MODEL, "messages": [{"role": "user", "content": text}], "max_tokens": 20, "temperature": 0, "chat_template_kwargs": {"enable_thinking": False}}
    answer = post(llama, body, os.environ.get("OPENAI_API_KEY", ""), 600, {"X-OpenWebUI-User-Email": email})
    return rule_allows(answer["choices"][0]["message"]["content"])


CHECK = """Before and after a change to a photo. Asked for: {change}
Is that change really visible in the second picture, with the rest of the photo still the same scene? Missing or half-done counts as no.
Answer with JSON only: {{"done": true or false, "seen": "<in five to ten words: what is wrong, empty when done>"}}"""


def read_check(text: str) -> tuple:
    """(came out, what is wrong); an unreadable check never spoils a picture."""
    m = re.search(r"\{.*\}", text or "", re.S)
    try:
        d = json.loads(m.group(0)) if m else {}
    except ValueError:
        d = {}
    return d.get("done") is not False, " ".join(str(d.get("seen") or "").split())[:120]


def check_change(before: str, after: bytes, change: str, llama: str, email: str) -> tuple:
    small = lambda raw: {"type": "image_url", "image_url": {"url": upright(raw, 768, "JPEG")}}
    content = [{"type": "text", "text": CHECK.format(change=change)}, small(base64.b64decode(before.split(",", 1)[1])), small(after)]
    body = {"model": CHAT_MODEL, "messages": [{"role": "user", "content": content}], "max_tokens": 90, "temperature": 0, "chat_template_kwargs": {"enable_thinking": False}}
    answer = post(llama, body, os.environ.get("OPENAI_API_KEY", ""), 600, {"X-OpenWebUI-User-Email": email})
    return read_check(answer["choices"][0]["message"]["content"])


async def base(request):
    """The 🎨 Generate module as Open WebUI loaded it, with its stored settings."""
    import sys

    from open_webui.models.functions import Functions
    from open_webui.utils.plugin import get_function_module_from_cache

    await get_function_module_from_cache(request, BASE)
    module = sys.modules[f"function_{BASE}"]
    return module, module.Valves(**(await Functions.get_function_valves_by_id(BASE) or {}))


class Tools:
    async def make_picture(self, prompt: str, shape: str = "square", look_up: str = "", __user__=None, __request__=None, __event_emitter__=None, __metadata__=None) -> str:
        """
        Make a new picture. Use it whenever the user wants to see something: a drawing, photo, logo, card, wallpaper, illustration. Not for diagrams, tables or code.
        :param prompt: English, 40-100 words, plain sentences: subject and what it does, place, light, colours, style (photo, watercolour, ...). Only what should be there, never "no ...". Text inside the picture in quotes.
        :param shape: "square", "wide" (landscapes, wallpapers) or "tall" (portraits, posters, phone).
        :param look_up: The one real thing in the picture whose exact looks matter and that you cannot know for sure: a product, car, building, logo, place. Full name with model, year and colour, for example "Apple MacBook Neo citrus". Real photos of it are then used, so in the prompt call it only by its kind ("the laptop"), without colour, shape or name. Empty for everything generic (a fox, a kitchen). Never a person.
        """
        return await self._run("make", prompt, "part", shape, look_up, "", __user__, __request__, __event_emitter__, __metadata__)

    async def change_picture(self, change: str, kind: str = "part", look_up: str = "", onto: str = "latest", __user__=None, __request__=None, __event_emitter__=None, __metadata__=None) -> str:
        """
        Change a picture of this chat: one uploaded by the user or one made here. Remove, add, replace or restyle something, or put something from a second uploaded photo or from the web into it.
        :param change: English, one to three sentences: exactly what changes and where, and that everything else stays the same. With several photos describe each by what it shows: "Put the brown dog from the garden photo on the sofa in the living room photo, same light."
        :param kind: "part" when something in it changes and the rest stays (default), "look" when the whole picture changes (style, season, time of day, light).
        :param look_up: A real thing to add whose exact looks matter and that the user did not upload: full name with model and colour, for example "Apple MacBook Neo citrus". Never a person. Else empty.
        :param onto: "latest" (default) changes the picture the user just uploaded, or the newest one. "previous" when the photo just uploaded only shows the thing to add to the picture from before.
        """
        return await self._run("edit", change, kind, None, look_up, onto, __user__, __request__, __event_emitter__, __metadata__)

    async def _run(self, task, prompt, kind, shape, look_up, onto, user, request, emitter, metadata) -> str:
        from open_webui.models.chats import Chats
        from open_webui.models.users import Users

        metadata, user = metadata or {}, user or {}
        chat_id, message_id = metadata.get("chat_id") or "", metadata.get("message_id") or ""
        g, valves = await base(request)

        async def emit(event, data):
            if emitter:
                await emitter({"type": event, "data": data})

        def answer(ok: bool, text: str) -> str:
            return json.dumps({"ok": ok, "note": text}, ensure_ascii=False)

        chat = await Chats.get_chat_by_id_and_user_id(chat_id, user.get("id") or "") if chat_id and user.get("id") else None
        branch = g.stored_branch(((chat.chat or {}).get("history") or {}) if chat else {}, message_id)
        said = g.user_texts(branch)
        # without the saved messages the hard block could not see what was really asked
        if not said:
            return answer(False, "Pictures need a saved chat with a message in words. Say so.")
        tx = TEXTS[g.language(said[-1])]
        prompt, thing = " ".join((prompt or "").split()), " ".join((look_up or "").split())[:120]
        if not prompt:
            return answer(False, "Empty prompt.")
        own = choose_pictures(branch, onto) if task == "edit" else []
        if task == "edit" and not own:
            return answer(False, "There is no picture in this chat yet. Ask the user to upload one, or make a new one.")
        if not allowed(message_id):
            return answer(False, "The picture of this answer is already there and visible. Finish with one short sentence; if the user wanted several, offer to make the next one.")

        async def blocked() -> str | None:
            try:
                verdict = await asyncio.to_thread(g.gate_check, said + [prompt] + ([thing] if thing else []), task == "edit", [])
                if not verdict.get("block") and not await asyncio.to_thread(ask_rule, said, f"{prompt} {thing}".strip(), g.LLAMA, user.get("email") or ""):
                    verdict = {"block": "rule"}
            except Exception:
                return answer(False, "The picture service does not answer. Say so, nothing was made.")
            if verdict.get("block"):
                await emit("status", {"description": tx["refused"], "done": True})
                return answer(False, "Refused by the picture rules. Say briefly that this picture is not possible; do not try again with other words.")
            return None

        stop = await blocked()
        if stop:
            return stop

        reference, missing = None, False
        if thing:
            await emit("status", {"description": tx["look"].format(thing), "done": False})
            try:
                reference = await asyncio.to_thread(find_reference, thing, g.LLAMA, user.get("email") or "")
            except Exception:
                reference = None
            missing = reference is None
            if reference:
                await emit("source", {"source": {"id": reference["source"], "name": reference["title"] or reference["source"], "url": reference["source"]}, "document": [f"Reference photo: {thing}"], "metadata": [{"source": reference["source"], "name": reference["title"] or reference["source"], "url": reference["source"]}]})

        cat = g.catalogue(valves.models)
        blank = task == "make" and reference is not None
        try:
            sources = [await self._load(g, u, user["id"]) for u in own[: SLOTS - (1 if reference else 0)]]
            if any(s is None for s in sources):
                return answer(False, "An uploaded picture could not be read. Ask the user to upload it again as JPG or PNG.")
        except Exception:
            return answer(False, "An uploaded picture could not be read. Ask the user to upload it again as JPG or PNG.")
        if len(sources) > 1 and (onto or "").strip().lower() != "previous":
            try:
                main, prompt = await asyncio.to_thread(plan_pictures, sources, prompt, said[-1], g.LLAMA, user.get("email") or "")
                sources, prompt = main_first(sources, prompt, main)
            except Exception:
                pass
        if reference:
            sources.append(reference["data"])
        if sources:
            several = len(sources) > 1 or blank
            model = g.pick(cat, "edit", EDITORS["part"] if several or (kind or "").strip().lower() != "look" else EDITORS["look"], valves.edit_model)
        else:
            model = g.pick(cat, "generate", PAINTER, valves.generate_model)
        if model is None:
            return answer(False, "No picture model is installed. Say so.")
        entry = cat[model]["edit" if sources else "generate"]
        size = size_of(shape)
        job = {"prompt": legend(prompt, len(sources), thing if reference else None, blank), "negative": None, "size": size}
        await emit("status", {"description": tx["change" if sources else "make"], "done": False})
        started = time.monotonic()
        try:
            owner = await Users.get_user_by_id(user["id"])
            files = await g.run_comfy(request, owner, "edit" if sources else "generate", on_blank(entry, size) if blank else entry, job, sources or None, {"chat_id": chat_id, "message_id": message_id})
        except Exception as e:
            refused = "image_refused" in str(e) or "403" in str(e)
            await emit("status", {"description": tx["refused" if refused else "failed"], "done": True})
            return answer(False, "Refused by the picture rules. Say so briefly." if refused else "Making the picture failed. Say so and offer to try again.")
        if not files:
            await emit("status", {"description": tx["failed"], "done": True})
            return answer(False, "Nothing came back. Say so and offer to try again.")

        if message_id:
            MADE.setdefault(message_id, []).append((((cat[model] or {}).get("label") or model).split(" (")[0], time.monotonic() - started))
            while len(MADE) > 500:
                MADE.pop(next(iter(MADE)))
        shown = [{"type": "image", **f} for f in files]
        shown = await Chats.add_message_files_by_id_and_message_id(chat_id, message_id, shown) or shown
        await emit("chat:message:files", {"files": shown})
        await emit("status", {"description": tx["done"], "done": True})
        if own:
            try:
                result = await g.file_bytes(FILE_RE.search(files[-1]["url"]).group(1), user["id"])
                came_out, wrong = await asyncio.to_thread(check_change, sources[0], result, prompt, g.LLAMA, user.get("email") or "")
            except Exception:
                came_out, wrong = True, ""
            if not came_out:
                return answer(False, f"The picture is visible, but the change did not come out ({wrong or 'not visible'}). Say that honestly in one or two short sentences and offer another try; do not claim it worked.")
        return answer(True, SHOWN + (NOT_FOUND if missing else ""))

    async def _load(self, g, url: str, user_id: str) -> str | None:
        data = await g.url_bytes(url, user_id)
        return await asyncio.to_thread(upright, data) if data else None
