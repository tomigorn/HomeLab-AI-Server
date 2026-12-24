"""
title: Picture
description: Makes a picture or changes one, inside the normal chat (local, through the image gate); looks up real things on the web first
version: 2.0.0
"""

import asyncio
import base64
import copy
import datetime
import io
import json
import os
import re
import statistics
import time
import urllib.request
from zoneinfo import ZoneInfo

# Everything that touches the gate, ComfyUI and the hard block lives in the 🎨 Generate action; this tool calls the same code.
BASE = "image_generate"
PICTURES = os.environ.get("PICTURES_URL", "http://172.30.10.20:8088/pictures")
CHAT_MODEL = "qwen4-35b-a3b"
SIZES = {"square": "1024x1024", "wide": "1216x832", "tall": "832x1216"}
# "look" = the whole picture changes (style, light, season); "part" = something in it changes, the rest stays. Only the second takes several pictures.
EDITORS = {"look": "flux2-klein-4b", "part": "qwen-image-edit-2511"}
PAINTER = "z-image-turbo"
OUTLINE = "sam3.1_multiplex_fp16.safetensors"
SLOTS = 3
# The owner's picture chat (image_setup.py)
OWN_CHAT = "image-uncensored"
# The model sometimes starts over or improves unasked
PER_ANSWER = 1
MAX_SIDE = 2048
# A change that did not come out is painted again; the user sees one picture
TRIES = 2
COUNTS: dict[str, int] = {}
# message id -> what the tool said about its picture, repeated when the model calls again
TOLD: dict[str, str] = {}
# message id -> [(picture model, seconds)], read by answer_stats for its line under the answer
MADE: dict[str, list] = {}
FILE_RE = re.compile(r"/api/v1/files/([A-Za-z0-9_-]+)/content")

TEXTS = {
    "en": {"look": "Looking for real photos: {}…", "make": "Painting", "change": "Working on the picture", "again": "Not right yet, painting it once more", "size": "Now the height", "done": "Picture ready", "refused": "Not possible", "failed": "The picture did not work out"},
    "de": {"look": "Ich suche echte Fotos: {}…", "make": "Ich male", "change": "Ich arbeite am Bild", "again": "Noch nicht richtig, ich male es nochmals", "size": "Jetzt die Grösse", "done": "Bild fertig", "refused": "Nicht möglich", "failed": "Das Bild hat nicht geklappt"},
}
SHOWN = "The picture is already visible to the user. Answer with one short, friendly sentence in the user's language. Do not describe the picture, repeat the prompt, name a model, or add a link or an image."
NOT_FOUND = " No real photo of it was found, so it is drawn from memory: say that in the sentence."
CHOOSE = """You choose a reference photo for an artist. The user needs to see exactly this thing: {thing}
The numbered photos come from the web. Pick the one that shows this very thing (right model, right colour) most clearly and completely, best alone on a plain background.
Not suitable: other models or colours, collages, screenshots, logos, boxes, and photos whose main subject is a person.
Answer with JSON only: {{"best": <number, 0 when none is suitable>}}"""


# Seconds per picture until enough own ones are measured (2026-12-23); the check afterwards included
USUAL = {"make": 55, "make2": 105, "look": 45, "part": 100, "part2": 150}
TOOK: dict[str, list] = {}
QUEUE = os.environ.get("QUEUE_STATUS_URL", "http://172.30.10.10:8080/queue/status")


def ask_queue() -> dict:
    """Counts only: {running, waiting, image}; without an answer there is simply no wait in the estimate."""
    try:
        with urllib.request.urlopen(QUEUE, timeout=3) as r:
            return json.loads(r.read())
    except Exception:
        return {}


def wait_before(queue: dict) -> int:
    """Rough seconds until the card is free: running answers finish side by side, a picture of somebody else first, then those already waiting."""
    running, waiting = queue.get("running") or 0, queue.get("waiting") or 0
    first = 90 if queue.get("image") else 30 if running else 0
    return first + (30 * -(-waiting // 3) if waiting else 0)


def usual(kind: str) -> int:
    seen = TOOK.get(kind) or []
    return round(statistics.median(seen)) if len(seen) >= 3 else USUAL[kind]


def remember(kind: str, seconds: float) -> None:
    TOOK[kind] = [*TOOK.get(kind, []), seconds][-10:]


def ready(lang: str, wait: int, work: int, now: datetime.datetime | None = None) -> str:
    now = now or datetime.datetime.now(datetime.timezone.utc)
    at = (now + datetime.timedelta(seconds=wait + work + 30)).astimezone(ZoneInfo("Europe/Zurich")).strftime("%H:%M")
    minutes, others = max(1, -(-(wait + work) // 60)), max(1, round(wait / 60)) if wait else 0
    if lang == "de":
        return f"fertig etwa um {at} (rund {minutes} Min.{f', davon {others} für andere Chats' if others else ''})"
    return f"ready around {at} (about {minutes} min{f', {others} of them for other chats' if others else ''})"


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


def all_pictures(branch: list) -> list:
    """Every picture of the chat, oldest first, uploaded and made."""
    return list(dict.fromkeys(u for m in branch or [] for u in pictures_of(m)))


KNOWN_STARTS = ("", "latest", "newest", "last", "current", "previous", "original")
BACK_RE = re.compile(r"^\s*(\d+)\s*back\s*$", re.I)


def described(onto: str | None) -> bool:
    """The start is named by what it shows ("the one with the red hat")."""
    o = (onto or "").strip().lower()
    return o not in KNOWN_STARTS and not BACK_RE.match(o)


def start_note(branch: list, start: str) -> str:
    """Which picture an earlier start was, for the sentence of the answer; empty for the newest."""
    versions = list(dict.fromkeys(u for m in branch or [] if m.get("role") == "assistant" for u in pictures_of(m)))
    if start in versions:
        n = versions.index(start) + 1
        return f" It was made from version {n} of {len(versions)}, as the user wished; later wishes are not in it unless repeated." if n < len(versions) else ""
    return " It was made from the user's original upload; the versions since are not in it." if versions else ""


def choose_pictures(branch: list, onto: str | None) -> list:
    """[the picture to change, further pictures to take things from]: the photos of the latest message, or the picture before them with these as extras; on request an earlier one."""
    branch, onto = branch or [], (onto or "").strip().lower()
    last_user = next((i for i in range(len(branch) - 1, -1, -1) if branch[i].get("role") == "user"), None)
    fresh = pictures_of(branch[last_user]) if last_user is not None else []
    # pictures made earlier in this very answer count as earlier ones
    earlier = [u for i, m in enumerate(branch) if i != last_user for u in pictures_of(m)]
    uploads = [pictures_of(m) for m in branch if m.get("role") == "user" and pictures_of(m)]
    versions = [u for m in branch if m.get("role") == "assistant" for u in pictures_of(m)]
    original = uploads[-1] if uploads else versions[:1]
    back = BACK_RE.match(onto)
    if onto == "original" and original:
        return original
    if back and (versions or original):
        n = int(back.group(1))
        return [versions[-1 - n]] if n < len(versions) else original
    if fresh and onto == "previous" and earlier:
        return [earlier[-1], *fresh]
    if fresh and not any(pictures_of(m) for m in branch[last_user + 1 :]):
        return fresh
    return earlier[-1:]


_NUM = {"one": 1, "two": 2, "three": 3, "four": 4, "ein": 1, "eine": 1, "einem": 1, "einer": 1, "zwei": 2, "drei": 3, "vier": 4}
_THING = r"(?:pictures?|images?|versions?|photos?|bilde?r?n?|versionen|version|fotos?)"
_COUNT = r"(\d|one|two|three|four|eine?[mr]?|zwei|drei|vier)"
AGO_RE = re.compile(rf"\b{_COUNT}\s+{_THING}\s+(?:ago|back|before|earlier|zurück|vorher|davor|früher)\b|\bvor\s+{_COUNT}\s+{_THING}\b|\bgo back {_COUNT}\b", re.I)
BEFORE_RE = re.compile(rf"\b(?:version|one|picture|image|photo)\s+(?:before|earlier)\b(?!\s+(?:the|a|my|your|his|her)\b)|\b(?:previous|earlier|last but one)\s+(?:{_THING}|one)\b|\b(?:version|bild|foto|das|die)\s+davor\b(?!\s+(?:stell|setz|leg))|\bvorherige[nrs]?\b|\bvorige[nrs]?\s+{_THING}\b", re.I)
ORIGINAL_RE = re.compile(r"\b(?:the|my|das|mein|vom|zum|to|use|take|nimm)\s+(?:nochmals?\s+|wieder\s+)?(?:das\s+)?originale?s?(?:bild|foto|s)?\b(?!\s+(?!picture|image|photo|version|bild|foto|again|and|but|instead|please|nochmal|wieder|und|aber|bitte)\w)|\bstart (?:over|again)\b|\bvon (?:vorne|vorn|neuem)\b|\bursprüngliche[nrs]?\s+(?:bild|foto|version)\b", re.I)


def wanted_start(text: str) -> str | None:
    """Where the user's own words say to go on from: "original", "2 back"; None = nothing said, the newest."""
    t = text or ""
    m = AGO_RE.search(t)
    if m:
        n = next(g for g in m.groups() if g).lower()
        return f"{int(n) if n.isdigit() else _NUM.get(n, 1)} back"
    if ORIGINAL_RE.search(t):
        return "original"
    return "1 back" if BEFORE_RE.search(t) else None


# Sizes move the outline, several things have several: such changes are painted on the whole picture
WHOLE_RE = re.compile(r"\b(?:bigger|larger|smaller|tall(?:er)?|short(?:er)?|huge|tiny|size[ds]?|gr(?:ö|oe)(?:ss|ß)er|kleiner|höher|breiter|wider|move[ds]?|each|every|all|both|two|three|four|five|\d+)\b", re.I)

FIND = """The numbered pictures are all from one chat, oldest first. The user wants to go on from this one: {what}
Answer with JSON only: {{"best": <number, 0 when none fits>}}"""


def find_described(photos: list, what: str, llama: str, email: str) -> int:
    """Number (from 1) of the picture the user describes, 0 = none."""
    content = [{"type": "text", "text": FIND.format(what=what[:300])}]
    for n, photo in enumerate(photos, 1):
        content += [{"type": "text", "text": f"Picture {n}:"}, {"type": "image_url", "image_url": {"url": upright(base64.b64decode(photo.split(",", 1)[1]), 512, "JPEG")}}]
    body = {"model": CHAT_MODEL, "messages": [{"role": "user", "content": content}], "max_tokens": 40, "temperature": 0, "chat_template_kwargs": {"enable_thinking": False}}
    answer = post(llama, body, os.environ.get("OPENAI_API_KEY", ""), 600, {"X-OpenWebUI-User-Email": email})
    return best_number(answer["choices"][0]["message"]["content"], len(photos))


PLAN = """Several photos were uploaded for one change. The user wrote: {said}
The change: {change}
The photos below were shuffled: words like "first photo" or "second photo" do NOT match the numbers below, go only by what you see.

Work in this order:
1. "shows": what each picture shows, in five words.
2. "main": the number of the ONE picture that is changed (the scene, room or group that stays); the others only give a person or thing.
3. "left_to_right": everybody visible in the main picture from left to right, each with hair and clothes ("man with glasses, light blue shirt"). Empty when there are no people.
4. "instruction": the change as one clear English instruction for an image editor that knows the pictures only by number.
   - Replace: "Replace only the <hair or glasses, clothes>, <n>th from the left in Picture <main>, with the <person> from Picture <other>. She stands exactly where he stood, same size, same light, her face and hair copied exactly from Picture <other>."
   - Add: "Add the <person> from Picture <other> to the group in Picture <main> as one more person <where and in which pose>, same size and light, face and hair copied exactly from Picture <other>. Everybody already there stays exactly as they are."
     Take place and pose from the user. Beside: "at the <left or right> edge, standing close beside the <neighbour>", hugging: "... and hugging them from the side with one arm". Beside and hugging always end with: "Move the camera back so that everybody fits completely in the picture, with free space at both edges." In front: "squatting in front of the group in the middle, head at the height of the others' waists, smiling at the camera". Nothing said: beside the group, on the side with more room.
   - With people always end with: "Only the new person wears <their clothes>; every other person keeps their own face, hair and clothes: " and what the direct neighbours wear.
5. "swap": only when exactly one person or thing of the main picture goes and one from another picture takes its place, else null.
   - "old": who or what goes, as seen in the main picture: hair or glasses, clothes, place from the left.
   - "new": who or what comes, with hair, clothes and "from Picture <other>", what they do there (standing, sitting on the bench), and clothes the user asked for.
   - "height": only when the user gives a height or wants them taller or shorter, else "". First "shorter: " or "taller: " compared with the person who goes, then which point of a direct neighbour the top of their head reaches: "shorter: the top of her head is only at the height of the mouth of the woman in the grey blazer". Count men as 178 cm and women as 165 cm unless told; below the top of a head the eyes are 11 cm, the mouth 18 cm, the chin 22 cm, the shoulders 30 cm.
When a person is added with a height, put that sentence into the instruction.
Answer with JSON only: {{"shows": [], "main": <number>, "left_to_right": [], "instruction": "<the instruction>", "swap": null or {{"old": "", "new": "", "height": ""}}}}"""


def read_plan(text: str, count: int, change: str) -> tuple:
    m = re.search(r"\{.*\}", text or "", re.S)
    try:
        d = json.loads(m.group(0)) if m else {}
    except ValueError:
        d = {}
    main = d.get("main")
    if not isinstance(main, int) or not 1 <= main <= count:
        return 1, change, None
    swap = d.get("swap")
    if not (isinstance(swap, dict) and all(isinstance(swap.get(k), str) and swap[k].strip() for k in ("old", "new")) and re.search(r"Picture \d", swap["new"])):
        swap = None
    if swap and not (isinstance(swap.get("height"), str) and swap["height"].strip()):
        swap.pop("height", None)
    return main, " ".join(str(d.get("instruction") or change).split()), swap


def plan_pictures(photos: list, change: str, said: str, llama: str, email: str) -> tuple:
    """(number of the photo to change, instruction with the photos' numbers, who is swapped for whom): uploads arrive in any order, so the numbers are fixed here."""
    content = [{"type": "text", "text": PLAN.format(said=said[-800:], change=change)}]
    for n, photo in enumerate(photos, 1):
        content += [{"type": "text", "text": f"Picture {n}:"}, {"type": "image_url", "image_url": {"url": upright(base64.b64decode(photo.split(",", 1)[1]), 640, "JPEG")}}]
    body = {"model": CHAT_MODEL, "messages": [{"role": "user", "content": content}], "max_tokens": 800, "temperature": 0, "chat_template_kwargs": {"enable_thinking": False}}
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


# The sizes FluxKontextImageScale chooses from (ComfyUI, nodes_flux.py); the box has to land on the same pixels
SIDES = [(672, 1568), (688, 1504), (720, 1456), (752, 1392), (800, 1328), (832, 1248), (880, 1184), (944, 1104), (1024, 1024), (1104, 944), (1184, 880), (1248, 832), (1328, 800), (1392, 752), (1456, 720), (1504, 688), (1568, 672)]
LOCATE = """Locate: {what}. Give the bounding box of the whole visible person or thing.
Answer with JSON only: {{"bbox_2d": [x1, y1, x2, y2]}} with coordinates from 0 to 1000 relative to the image."""
GAP = "Picture 1 has one flat grey shape: somebody or something is missing there. Put {new} exactly there, clearly visible and complete, as a natural part of the scene. Copied from its own picture, not from these words: the same face, the same hair with its exact curls, length and colour, the same clothes, natural build and proportions, not stretched to fill the grey shape; only what is left of the grey around it becomes background. Same light as the others. Everybody and everything else stays as it is."
HEIGHT = "Make {who} {way}: {height}, the whole body {size} in proportion. Fill in the background behind. Everybody else stays exactly as they are."


def read_box(text: str) -> list | None:
    m = re.search(r"\[\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*\]", text or "")
    if not m:
        return None
    x1, y1, x2, y2 = (min(1000, int(v)) for v in m.groups())
    return [x1, y1, x2, y2] if x2 - x1 >= 20 and y2 - y1 >= 20 else None


def locate(photo: str, what: str, llama: str, email: str) -> tuple | None:
    """(size of the photo, box 0-1000 around `what`), seen by the chat model."""
    from PIL import Image

    raw = base64.b64decode(photo.split(",", 1)[1])
    content = [{"type": "image_url", "image_url": {"url": upright(raw, 1024, "JPEG")}}, {"type": "text", "text": LOCATE.format(what=what)}]
    body = {"model": CHAT_MODEL, "messages": [{"role": "user", "content": content}], "max_tokens": 120, "temperature": 0, "chat_template_kwargs": {"enable_thinking": False}}
    answer = post(llama, body, os.environ.get("OPENAI_API_KEY", ""), 600, {"X-OpenWebUI-User-Email": email})
    box = read_box(answer["choices"][0]["message"]["content"])
    return (Image.open(io.BytesIO(raw)).size, box) if box else None


def fitted(size: tuple, box: list) -> tuple:
    """((width, height), (x, y, width, height) of the box) after the editor's own scaling: nearest shape, cut around the centre."""
    w, h = size
    width, height = min(SIDES, key=lambda s: abs(w / h - s[0] / s[1]))
    f = max(width / w, height / h)
    dx, dy = (w * f - width) / 2, (h * f - height) / 2
    x1, x2 = (round(max(0, min(width, v * w * f / 1000 - dx))) for v in (box[0], box[2]))
    y1, y2 = (round(max(0, min(height, v * h * f / 1000 - dy))) for v in (box[1], box[3]))
    return (width, height), (x1, y1, max(1, x2 - x1), max(1, y2 - y1))


def with_gap(entry: dict, size: tuple, box: list, cut: bool = True) -> dict | None:
    """The editor's workflow painting only inside the outline (SAM 3.1) of the person or thing in `box`, all other pixels are the photo's own. `cut`: they are taken out first, for somebody else."""
    out = copy.deepcopy(entry)
    wf = out["workflow"]
    wf = json.loads(wf) if isinstance(wf, str) else wf
    if not all(n in wf for n in ("scale", "enc", "sample", "decode", "save")):
        return None
    (width, height), (x, y, w, h) = fitted(size, box)

    def node(name, kind, **inputs):
        wf[name] = {"class_type": kind, "inputs": inputs}

    node("sam", "CheckpointLoaderSimple", ckpt_name=OUTLINE)
    node("box", "PrimitiveBoundingBox", x=x, y=y, width=w, height=h)
    node("find", "SAM3_Detect", model=["sam", 0], image=["scale", 0], bboxes=["box", 0], threshold=0.5, refine_iterations=2, individual_masks=False)
    # first smaller, so that specks vanish, then wider than the person was
    node("clean", "GrowMask", mask=["find", 0], expand=-5, tapered_corners=True)
    node("grow", "GrowMask", mask=["clean", 0], expand=29, tapered_corners=True)
    node("soft", "ImageBlur", image=["grow", 0], blur_radius=10, sigma=5.0)
    if cut:
        node("grey", "EmptyImage", width=width, height=height, batch_size=1, color=0x808080)
        node("gap", "ImageCompositeMasked", destination=["scale", 0], source=["grey", 0], x=0, y=0, resize_source=False, mask=["grow", 0])
        for n in wf.values():
            if n["class_type"] == "TextEncodeQwenImageEditPlus":
                n["inputs"]["image1"] = ["gap", 0]
        wf["enc"]["inputs"]["pixels"] = ["gap", 0]
    node("room", "SetLatentNoiseMask", samples=["enc", 0], mask=["grow", 0])
    wf["sample"]["inputs"]["latent_image"] = ["room", 0]
    node("paste", "ImageCompositeMasked", destination=["scale", 0], source=["decode", 0], x=0, y=0, resize_source=False, mask=["soft", 0])
    wf["save"]["inputs"]["images"] = ["paste", 0]
    out["workflow"] = wf
    return out


def legend(prompt: str, total: int, looked_up: str | None, blank: bool, planned: bool = False) -> str:
    """The editor knows its inputs as Picture 1, 2, 3: say what each one is for."""
    if total == 0 or (total == 1 and not looked_up):
        return prompt
    notes = []
    if not blank and not planned:
        notes.append("Picture 1 is the photo to change; every person and thing already in it stays, unless named above.")
    if looked_up:
        notes.append(f"Picture {total} shows the real {looked_up}: copy it exactly as it is there, same muted natural colours, shape and proportions, standing on its own without a stand.")
    if blank:
        notes.append("Make a completely new picture; do not copy the background of the reference.")
    return " ".join([prompt.rstrip(". ") + ".", *notes])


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
    found = post(PICTURES, {"query": thing, "count": 8}, os.environ.get("EXTERNAL_WEB_SEARCH_API_KEY", "").strip(), 60)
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


CHECK = """Before and after a change to a photo. Asked for: {change}
Is that change really visible in the second picture, with the rest of the photo still the same scene? No: it is missing, only half done, happened to the wrong person or thing, somebody else vanished or changed, extra arms or hands, flat grey patches that were not there before. Matters of taste (pose, crop, how elegant it looks) never count as no.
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
    async def make_picture(self, prompt: str, shape: str = "square", look_up: str = "", __user__=None, __request__=None, __event_emitter__=None, __metadata__=None, __model__=None) -> str:
        """
        Make a new picture. Use it whenever the user wants to see something: a drawing, photo, logo, card, wallpaper, illustration. Not for diagrams, tables or code.
        :param prompt: English, 40-100 words, plain sentences: subject and what it does, place, light, colours, style (photo, watercolour, ...). Only what should be there, never "no ...". Text inside the picture in quotes.
        :param shape: "square", "wide" (landscapes, wallpapers) or "tall" (portraits, posters, phone).
        :param look_up: ALWAYS filled when the picture shows something that exists in reality with looks of its own: a product, car, building, place, logo, flag, uniform, instrument, animal breed, plant variety, dish. A description is never good enough, also when you believe you know it. Full name with model, year and colour, for example "Apple MacBook Neo citrus", "Bernese mountain dog", "Zytglogge Bern". With several, the most important one. Real photos of it are then used, so in the prompt call it only by its kind ("the laptop"), without colour, shape or name. Empty only for the generic (a fox, a kitchen). Never a person.
        """
        return await self._run("make", prompt, "part", shape, look_up, "", "", __user__, __request__, __event_emitter__, __metadata__, __model__)

    async def change_picture(self, change: str, kind: str = "part", look_up: str = "", onto: str = "latest", only: str = "", __user__=None, __request__=None, __event_emitter__=None, __metadata__=None, __model__=None) -> str:
        """
        Change a picture of this chat: one uploaded by the user or one made here. Remove, add, replace or restyle something, or put something from a second uploaded photo or from the web into it.
        :param change: English, one to three sentences: exactly what changes and where, and that everything else stays the same. With several photos describe each by what it shows: "Put the brown dog from the garden photo on the sofa in the living room photo, same light."
            A person's height: pass on the centimetres the user gave; taller or shorter in a finished picture: say which point of a neighbour the top of the head reaches (eyes, mouth, chin, shoulder), men count as 178 cm, women as 165 cm unless known.
        :param kind: "part" when something in it changes and the rest stays (default), "look" when the whole picture changes (style, season, time of day, light).
        :param look_up: ALWAYS filled when something is added or changed into something that exists in reality with looks of its own and the user did not upload it: product, car, building, logo, uniform, animal breed, plant variety. A description is never good enough. Full name with model and colour, for example "Apple MacBook Neo citrus". Never a person: people come only from photos the user uploads. Else empty.
        :param onto: Which picture the change starts from. "latest" (default): the photo just uploaded, else the newest picture of the chat; use it for every follow-up wish ("bigger", "more of them", "without the hat"). "original": the user's own upload again, when they are unhappy with the versions ("take the original", "start over"). "1 back", "2 back": that many versions before the newest ("the version before", "I liked the one 2 pictures ago"). Or a short description when they name it by what it shows ("the one with the red hat"). "previous": the photo just uploaded only shows a thing to add to the picture from before. When you go back, put every earlier wish that still holds into the change.
        :param only: When there are several people or things and just one of them gets other clothes, hair or colours: who or what, as seen in the picture ("the woman with red hair in the white shirt"). Empty for adding, removing, swapping, moving, several things at once, and every change of size (bigger, taller, shorter).
        """
        return await self._run("edit", change, kind, None, look_up, onto, only, __user__, __request__, __event_emitter__, __metadata__, __model__)

    async def _run(self, task, prompt, kind, shape, look_up, onto, only, user, request, emitter, metadata, model_used=None) -> str:
        from open_webui.models.chats import Chats
        from open_webui.models.users import Users

        metadata, user = metadata or {}, user or {}
        chat_id, message_id = metadata.get("chat_id") or "", metadata.get("message_id") or ""
        g, valves = await base(request)

        async def emit(event, data):
            if emitter:
                await emitter({"type": event, "data": data})

        def answer(ok: bool, text: str) -> str:
            out = json.dumps({"ok": ok, "note": text}, ensure_ascii=False)
            if message_id:
                TOLD[message_id] = out
                while len(TOLD) > 500:
                    TOLD.pop(next(iter(TOLD)))
            return out

        # the extra family rules count everywhere but in the owner's own picture chat; an unknown chat counts as a family one
        family = (model_used or {}).get("id") != OWN_CHAT
        chat = await Chats.get_chat_by_id_and_user_id(chat_id, user.get("id") or "") if chat_id and user.get("id") else None
        branch = g.stored_branch(((chat.chat or {}).get("history") or {}) if chat else {}, message_id)
        said = g.user_texts(branch)
        # without the saved messages the hard block could not see what was really asked
        if not said:
            return answer(False, "Pictures need a saved chat with a message in words. Say so.")
        lang = g.language(said[-1])
        tx = TEXTS[lang]
        prompt, thing = " ".join((prompt or "").split()), " ".join((look_up or "").split())[:120]
        if not prompt:
            return answer(False, "Empty prompt.")
        newest = next((m for m in reversed(branch) if m.get("role") == "user"), {})
        if task == "edit" and (onto or "").strip().lower() in ("", "latest", "newest", "current") and not pictures_of(newest):
            onto = wanted_start(said[-1]) or onto
        own = choose_pictures(branch, onto) if task == "edit" else []
        if own and described(onto):
            every = all_pictures(branch)[-8:]
            try:
                n = await asyncio.to_thread(find_described, [await self._load(g, u, user["id"]) for u in every], onto, g.LLAMA, user.get("email") or "")
            except Exception:
                n = 0
            if not n:
                return answer(False, "None of the pictures in this chat fits that description. Ask in one sentence which one is meant, for example the original or how many versions back.")
            own = [every[n - 1]]
        if task == "edit" and not own:
            return answer(False, "There is no picture in this chat yet. Ask the user to upload one, or make a new one.")
        if not allowed(message_id):
            # never a second picture, and never a better story than the first call told
            return TOLD.get(message_id) or json.dumps({"ok": False, "note": "One picture per answer. Finish with one short sentence."})

        async def blocked() -> str | None:
            try:
                verdict = await asyncio.to_thread(g.gate_check, said + [prompt] + ([thing] if thing else []), task == "edit", [])
                if not verdict.get("block") and await asyncio.to_thread(g.ask_rules, said, f"{prompt} {thing}".strip(), task == "edit", user.get("email") or "", family):
                    verdict = {"block": "rule"}
            except g.RulesProblem as e:
                return answer(False, f"No picture: {e}. The administrator has to look at the picture rules (sudo ai-rules-check). Say that.")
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
        planned, swap, place = False, None, None
        last_user = next((m for m in reversed(branch) if m.get("role") == "user"), {})
        # the picture from before the upload is always the one that changes
        fixed = own[:1] and own[0] not in pictures_of(last_user)
        if len(sources) > 1:
            try:
                main, text, swap = await asyncio.to_thread(plan_pictures, sources, prompt, said[-1], g.LLAMA, user.get("email") or "")
                if fixed and main != 1:
                    raise ValueError("another picture was chosen")
                prompt = text
                if swap:
                    swap["new"] = main_first(sources, swap["new"], main)[1]
                sources, prompt = main_first(sources, prompt, main)
                planned = "Picture" in prompt
            except Exception:
                swap = None
        if swap and not reference:
            try:
                place = await asyncio.to_thread(locate, sources[0], swap["old"], g.LLAMA, user.get("email") or "")
            except Exception:
                place = None
        # one of several gets other clothes: the editor likes to dress the neighbour as well
        single = None
        if len(own) == 1 and not reference and (only or "").strip() and (kind or "").strip().lower() != "look" and not WHOLE_RE.search(f"{prompt} {only}"):
            try:
                single = await asyncio.to_thread(locate, sources[0], " ".join(only.split())[:200], g.LLAMA, user.get("email") or "")
            except Exception:
                single = None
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
        plain, gap = entry, with_gap(entry, *place) if place else None
        entry = gap or (with_gap(entry, *single, cut=False) if single else None) or entry
        job = {"prompt": GAP.format(new=swap["new"].strip().rstrip(".")) if gap else legend(prompt, len(sources), thing if reference else None, blank, planned), "negative": None, "size": size}
        effort = ("look" if model == EDITORS["look"] else "part2" if len(sources) > 1 else "part") if own else "make2" if sources else "make"

        async def announce(what: str, kind: str) -> int:
            wait = wait_before(await asyncio.to_thread(ask_queue))
            await emit("status", {"description": f"{tx[what]}, {ready(lang, wait, usual(kind))}", "done": False})
            return wait

        others = await announce("change" if own else "make", effort)
        started = time.monotonic()
        owner = await Users.get_user_by_id(user["id"])
        files, came_out, wrong = [], True, ""
        for attempt in range(TRIES if own else 1):
            if attempt:
                others = await announce("again", effort)
            begun = time.monotonic()
            try:
                made = await g.run_comfy(request, owner, "edit" if sources else "generate", on_blank(entry, size) if blank else entry, job, sources or None, {"chat_id": chat_id, "message_id": message_id})
            except Exception as e:
                if files:
                    break
                refused = "image_refused" in str(e) or "403" in str(e)
                await emit("status", {"description": tx["refused" if refused else "failed"], "done": True})
                return answer(False, "Refused by the picture rules. Say so briefly." if refused else "Making the picture failed. Say so and offer to try again.")
            files = made or files
            if made and not others:
                remember(effort, time.monotonic() - begun)
            if not own or not made:
                break
            try:
                result = await g.file_bytes(FILE_RE.search(made[-1]["url"]).group(1), user["id"])
                came_out, wrong = await asyncio.to_thread(check_change, sources[0], result, f"{swap['old']} is gone, in that place is now {swap['new']}" if gap else prompt, g.LLAMA, user.get("email") or "")
            except Exception:
                came_out, wrong = True, ""
            if came_out:
                break
            job = {**job, "prompt": f"{job['prompt']} Important, this went wrong before: {wrong or 'the change was not visible'}."}
        # painted into the gap a person takes over the old one's height, so a wanted height is a pass of its own
        short_of = False
        if files and came_out and gap and swap.get("height"):
            who = re.sub(r",?\s*\(?(from|in) Picture \d\)?", "", swap["new"]).strip().rstrip(".")
            way, _, height = swap["height"].strip().rstrip(".").rpartition(": ")
            way = "taller" if way.strip().lower() == "taller" else "shorter"
            wish = HEIGHT.format(who=who, way=way, height=height, size="larger" if way == "taller" else "smaller")
            await announce("size", "part")
            try:
                before = await self._load(g, files[-1]["url"], user["id"])
                resized = await g.run_comfy(request, owner, "edit", plain, {**job, "prompt": wish}, [before], {"chat_id": chat_id, "message_id": message_id})
                result = await g.file_bytes(FILE_RE.search(resized[-1]["url"]).group(1), user["id"])
                fits, _ = await asyncio.to_thread(check_change, before, result, wish, g.LLAMA, user.get("email") or "")
                files, short_of = (resized, False) if fits else (files, True)
            except Exception:
                short_of = True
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
        if not came_out:
            return answer(False, f"The picture is visible to the user. The automatic check was not satisfied, also not at the second try ({wrong or 'change not visible'}), but it is sometimes wrong. Say in one or two short sentences what may not be right and ask the user to look; if it is wrong, other words or smaller steps help. Do not claim it worked, do not claim it failed, do not call the tool again.")
        return answer(True, SHOWN + (start_note(branch, own[0]) if own else "") + (NOT_FOUND if missing else "") + (" The swap worked, but the height could not be adjusted: say that in the sentence." if short_of else ""))

    async def _load(self, g, url: str, user_id: str) -> str | None:
        data = await g.url_bytes(url, user_id)
        return await asyncio.to_thread(upright, data) if data else None
