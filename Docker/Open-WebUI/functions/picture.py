"""
title: Picture
description: Makes a picture or changes one, inside the normal chat (local, through the image gate); looks up real things on the web first
version: 2.1.0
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
# Several wishes at once: the editor drops some, so each is painted on its own
STEPS = 3
# message id -> what the tool said about its picture, repeated when the model calls again
TOLD: dict[str, str] = {}
# message id -> [(picture model, seconds)], read by answer_stats for its line under the answer
MADE: dict[str, list] = {}
FILE_RE = re.compile(r"/api/v1/files/([A-Za-z0-9_-]+)/content")

TEXTS = {
    "en": {"look": "Looking for real photos: {}…", "make": "Painting", "change": "Working on the picture", "again": "Not right yet, painting it once more", "size": "Now the height", "step": " (step {} of {})", "room": "Making the place wider first", "done": "Picture ready", "refused": "Not possible", "failed": "The picture did not work out"},
    "de": {"look": "Ich suche echte Fotos: {}…", "make": "Ich male", "change": "Ich arbeite am Bild", "again": "Noch nicht richtig, ich male es nochmals", "size": "Jetzt die Grösse", "step": " (Schritt {} von {})", "room": "Zuerst mache ich Platz daneben", "done": "Bild fertig", "refused": "Nicht möglich", "failed": "Das Bild hat nicht geklappt"},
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

# What goes leaves shadows and handles outside its outline
REMOVE_RE = re.compile(r"^\s*(?:please\s+)?(?:remove|delete|erase|take\s+(?:away|out|off)|get rid of|clear)\b", re.I)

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
   - "new": who or what comes, with hair, clothes and "from Picture <other>", what they do there (standing, sitting on the bench), and other clothes only when the user's own words ask for them; else the clothes from their own picture.
   - "height": only when the user gives a height or wants them taller or shorter, else "". First "shorter: " or "taller: " compared with the person who goes, then which point of a direct neighbour the top of their head reaches: "shorter: the top of her head is only at the height of the mouth of the woman in the grey blazer". Count men as 178 cm and women as 165 cm unless told; below the top of a head the eyes are 11 cm, the mouth 18 cm, the chin 22 cm, the shoulders 30 cm.
When a person is added with a height, put that sentence into the instruction.
Answer with JSON only: {{"shows": [], "main": <number>, "left_to_right": [], "instruction": "<the instruction>", "swap": null or {{"old": "", "new": "", "height": ""}}}}"""


CLOTHES_RE = re.compile(r"shirt|blouse|sweater|pullover|jumper|jacket|jacke|blazer|coat|mantel|dress|kleid|suit\b|anzug|trouser|pants|hose|jeans|skirt|\brock\b|\bwear|\bträgt|\btragen|cloth|outfit|hemd|bluse|uniform|costume|kostüm", re.I)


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
    m = re.search(r"\[\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*\]", text or "")
    if not m:
        return None
    x1, y1, x2, y2 = (min(1000, int(float(v))) for v in m.groups())
    return [x1, y1, x2, y2] if x2 - x1 >= 20 and y2 - y1 >= 20 else None


def locate(photo: str, what: str, llama: str, email: str) -> tuple | None:
    """(size of the photo, box 0-1000 around `what`), seen by the chat model; without a box a swap would be painted over everybody, so it is asked up to three times."""
    from PIL import Image

    raw = base64.b64decode(photo.split(",", 1)[1])
    content = [{"type": "image_url", "image_url": {"url": upright(raw, 1024, "JPEG")}}, {"type": "text", "text": LOCATE.format(what=re.sub(r"\s*\b(?:in|from) (?:the )?Picture \d\b", "", what, flags=re.I))}]
    for warmth in (0, 0.4, 0.8):
        body = {"model": CHAT_MODEL, "messages": [{"role": "user", "content": content}], "max_tokens": 120, "temperature": warmth, "chat_template_kwargs": {"enable_thinking": False}}
        try:
            box = read_box(post(llama, body, os.environ.get("OPENAI_API_KEY", ""), 600, {"X-OpenWebUI-User-Email": email})["choices"][0]["message"]["content"])
        except Exception as e:
            print(f"picture: no place, {type(e).__name__}", flush=True)
            continue
        if box:
            return Image.open(io.BytesIO(raw)).size, box
        print("picture: no place, unreadable answer", flush=True)
    return None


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


SPLIT = """A picture is changed by an image editor that is reliable with ONE change at a time and forgets some when given several. The user wrote: {said}
The change: {change}
Split it into the fewest steps, at most {most}, painted one after the other, each on the result of the one before. No wish may get lost, none may be invented.
- One step: everything about the same person or thing (coat, hat and hair of the same woman); removing several things; replacing or swapping somebody or something for another, with their height and clothes (never "remove" and then "add"); somebody added, with what they wear, where they stand and what they do (hugging, holding).
- Steps of their own: other clothes for somebody already there AND somebody or something added; changes to different people or things; something removed AND something else added.
- Example: "replace the man with her" is one step. "replace the man with her and give the boy a hat" is two.
- Order: remove first, then change what is there, add last.
"change": complete English instruction for this step alone, with every detail the user gave for it, naming people and things by how they look at that moment (after a new red coat: "the woman in the red coat"), ending with what stays as it is. Copy names of photos and pictures as they are written.
"only": who or what, as seen before this step, when the step gives exactly one person or thing other clothes, hair or colours; else "".
"extra": true when the step needs {extra}; else false.
"adds": only when the step puts a new person, animal or character into the picture, else null:
   - "side": "left" or "right" when the new one stands beside somebody or hugs them from the side: the side with more room, or the one the user named. "" when there is already an empty space as wide as a person beside them (on the bench, on the floor), or when they are in front, behind, between, on something, or small.
   - "scene": where and how they stand. Beside somebody of similar height, copy this and fill it in: "It stands close beside <the person at the right edge of the group>, shoulder to shoulder, slightly overlapped by them, its face as high as the others' faces, cut off by the lower edge of the picture just like the others." Hugging: "It stands close against <her>, its arm around <her> shoulders, its face as high as <hers>, cut off by the lower edge of the picture just like <her>." Small ones, sitting ones, in front, or when nobody is cut off by the lower edge: say it accordingly in one or two sentences. Name people only by their place or as him and her, never by their clothes.
   - "place": what the surroundings look like on that side, in five to ten words ("paved square, green hedge, trees, white building").
   - "style": "film" for a cartoon or fantasy character in a photo, "flat" when the user asks for a flat or hand-drawn one, else "same".
Answer with JSON only: {{"steps": [{{"change": "", "only": "", "extra": false, "adds": null}}]}}"""

# Somebody new beside the others: the place itself is painted wider first, so nobody has to go, shrink or lose a hand for them (tried 2026-12-24; both in one pass left seams, blur and a second floor)
ROOM = "The flat grey strip on the {side} of the picture is empty. Fill it completely: continue the place beside it ({place}) to the {side} edge, sharp and in the same perspective and light; only what is already there goes on: a wall stays that wall, and where the ground can be seen it runs through with the same surface, pattern and colour. Nobody and nothing new is added. Everybody stays exactly as they are. No grey is left."
ADD = "{change} {scene} There is free room on the {side} of the picture for this."
BACK = "{change} {scene} Move the camera back so that everybody fits completely in the picture, with free space at both edges."
SIDE_RE = re.compile(r"\b(?:left|right|links|rechts|linken?|rechten?)\b", re.I)
CAMERA_RE = re.compile(r"Move the camera back[^.]*\.", re.I)
STYLES = {
    "film": "It is a cartoon character with big eyes and simple shapes, but rendered with real fur, fabric and volume like in a modern animated film: same light from the same side as the others, soft shadow where it touches its neighbour, same sharpness, not a flat drawing, not a sticker.",
    "flat": "Only the new one is drawn; the place behind it is a sharp photo up to the edge, as detailed as behind the others. A soft shadow on the ground and where it touches its neighbour.",
    "known": "It is exactly the character from Picture 2: the same head, shapes, proportions and colours, not turned into a real animal or person. Here it is a three-dimensional figure as in a modern animated film: rounded volume, soft shading, same light from the same side as the others, soft shadow where it sits or stands and where it touches its neighbour, no black outline, not a flat drawing.",
    "same": "In exactly the same style as the rest of the picture: same light from the same side, soft shadow where they touch their neighbour, same sharpness.",
}
STAY = "Everybody who was already there stays exactly as they are: same place, same size, same face, same clothes, their own hands at the end of their own sleeves. Nobody's clothes are copied onto the new one."


def add_text(change: str, adds: dict, wide: bool) -> str:
    """The instruction for somebody new. "Cartoon" alone makes the editor draw a flat sticker, whatever else is said."""
    if adds["style"] == "film":
        change = re.sub(r"\b(?:cartoon|comic)\b", "animated-film", change, flags=re.I)
    form = ADD if wide else BACK if adds["side"] else "{change} {scene}"
    return " ".join([form.format(change=change, **adds).strip(), STYLES[adds["style"]], STAY])


def read_adds(adds) -> dict | None:
    if not isinstance(adds, dict):
        return None
    side, scene, place, style = (" ".join(adds[k].split()) if isinstance(adds.get(k), str) else "" for k in ("side", "scene", "place", "style"))
    return {"side": side.lower() if side.lower() in ("left", "right") else "", "scene": scene, "place": place or "the same place", "style": style.lower() if style.lower() in ("film", "flat") else "same"}


def widened(photo: str, side: str) -> str | None:
    """The picture with about a third more width on one side, flat grey; None when it is too wide already. The new shape is one the editor paints in, so nothing is cut."""
    from PIL import Image

    img = Image.open(io.BytesIO(base64.b64decode(photo.split(",", 1)[1]))).convert("RGB")
    w, h = img.size
    wide = next((a / b for a, b in SIDES if a / b >= 1.28 * w / h), None)
    if not wide:
        return None
    more = round(h * wide) - w
    out = Image.new("RGB", (w + more, h), (128, 128, 128))
    out.paste(img, (0 if side == "right" else more, 0))
    buf = io.BytesIO()
    out.save(buf, "PNG")
    return "data:image/png;base64," + base64.b64encode(buf.getvalue()).decode()


def read_steps(text: str, change: str, only: str = "") -> list:
    """The steps of a change; anything unclear is one step with the change as it was."""
    whole = [{"change": change, "only": only, "extra": True}]
    m = re.search(r"\{.*\}", text or "", re.S)
    try:
        steps = json.loads(m.group(0)).get("steps") if m else None
    except ValueError:
        steps = None
    if isinstance(steps, list) and len(steps) == 1 and isinstance(steps[0], dict) and read_adds(steps[0].get("adds")):
        whole[0]["adds"] = read_adds(steps[0]["adds"])
    if not isinstance(steps, list) or not 2 <= len(steps) <= STEPS:
        return whole
    if not all(isinstance(x, dict) and isinstance(x.get("change"), str) and x["change"].strip() for x in steps):
        return whole
    return [{"change": " ".join(x["change"].split()), "only": x["only"] if isinstance(x.get("only"), str) else "", "extra": x.get("extra") is True, **({"adds": read_adds(x["adds"])} if read_adds(x.get("adds")) else {})} for x in steps]


def split_change(photos: list, change: str, said: str, only: str, extra: str, llama: str, email: str) -> list:
    """[{change, only, extra}] in the order they are painted; `extra`: what besides the picture itself is at hand."""
    content = [{"type": "text", "text": SPLIT.format(said=said[-800:], change=change, most=STEPS, extra=extra or "another photo (there is none, so always false)")}]
    for n, photo in enumerate(photos, 1):
        content += [*([{"type": "text", "text": f"Photo {n}:"}] if len(photos) > 1 else []), {"type": "image_url", "image_url": {"url": upright(base64.b64decode(photo.split(",", 1)[1]), 640, "JPEG")}}]
    for warmth in (0, 0.4, 0.8):
        body = {"model": CHAT_MODEL, "messages": [{"role": "user", "content": content}], "max_tokens": 1200, "temperature": warmth, "chat_template_kwargs": {"enable_thinking": False}}
        try:
            text = post(llama, body, os.environ.get("OPENAI_API_KEY", ""), 600, {"X-OpenWebUI-User-Email": email})["choices"][0]["message"]["content"]
            if json.loads(re.search(r"\{.*\}", text, re.S).group(0))["steps"]:
                return read_steps(text, change, only)
        except Exception as e:
            print(f"picture: no split, {type(e).__name__}", flush=True)
    return read_steps("", change, only)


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


def seam(before: str, after: bytes, side: str) -> bool:
    """Is there a straight line where the added part begins? Share of rows with a jump at one and the same column there: 0.36 and more with a seam, up to 0.15 without (20 pictures, 2026-12-24)."""
    from PIL import Image

    w, h = Image.open(io.BytesIO(base64.b64decode(before.split(",", 1)[1]))).size
    img = Image.open(io.BytesIO(after)).convert("RGB")
    width, height = img.size
    old = round(height * w / h)
    at = old if side == "right" else width - old
    if not 20 < at < width - 20:
        return False
    px = img.crop((at - 17, 0, at + 18, height)).load()
    hits = [0] * 34
    for y in range(0, height, 2):
        jump = [max(abs(px[x + 1, y][c] - px[x, y][c]) for c in range(3)) for x in range(34)]
        for x in range(8, 26):
            near = sorted(jump[x - 7 : x - 1] + jump[x + 2 : x + 8])
            hits[x] += jump[x] >= 4 and jump[x] > 2.5 * max(1, near[-2])
    return max(hits) > 0.25 * height / 2


def plain_room(photo: str, side: str) -> str | None:
    """The wider picture when its edge is a plain wall or sky: the edge simply goes on, nothing has to be painted (a painter invents corners and floors there). None when anything else touches the edge."""
    from PIL import Image, ImageChops, ImageFilter

    wide = widened(photo, side)
    if not wide:
        return None
    img = Image.open(io.BytesIO(base64.b64decode(photo.split(",", 1)[1]))).convert("RGB")
    w, h = img.size
    band = 9
    edge = img.crop((w - band, 0, w, h) if side == "right" else (0, 0, band, h))
    smooth = edge.resize((1, h)).filter(ImageFilter.GaussianBlur(3))
    column, px = smooth.load(), edge.load()
    near = lambda a, b, most: max(abs(a[c] - b[c]) for c in range(3)) <= most
    rows = range(0, h, 3)
    if not all(near(column[0, y], column[0, max(0, y - 9)], 10) for y in rows) or sum(not near(px[x, y], column[0, y], 14) for y in rows for x in range(0, band, 3)) > 0.01 * len(rows) * band / 3:
        return None
    out = Image.open(io.BytesIO(base64.b64decode(wide.split(",", 1)[1]))).convert("RGB")
    more = out.width - w
    # a soft gradient with a little grain: single rows would show as stripes
    soft = edge.resize((1, max(4, h // 120)), Image.BOX).resize((more, h), Image.BICUBIC)
    grain = Image.effect_noise((more, h), 1.5)
    out.paste(ImageChops.add(soft, Image.merge("RGB", [grain] * 3), 1, -128), (w if side == "right" else 0, 0))
    buf = io.BytesIO()
    out.save(buf, "PNG")
    return "data:image/png;base64," + base64.b64encode(buf.getvalue()).decode()


def without_grey(before: str, after: bytes, side: str) -> bytes | None:
    """The wider picture without a flat grey rest at its outer edge; None when more than a third of the added part stayed grey."""
    from PIL import Image

    w, h = Image.open(io.BytesIO(base64.b64decode(before.split(",", 1)[1]))).size
    img = Image.open(io.BytesIO(after)).convert("RGB")
    width, height = img.size
    px = img.load()

    def flat(x: int) -> bool:
        column = [px[x, y] for y in range(0, height, 4)]
        return all(max(c) - min(c) < 12 and 100 < c[0] < 175 for c in column) and max(c[0] for c in column) - min(c[0] for c in column) < 16

    rest = next((n for n in range(width) if not flat(width - 1 - n if side == "right" else n)), width)
    if rest < 3:
        return after
    if rest > (width - height * w / h) / 3:
        return None
    # the border itself is a little soft
    cut = rest + 4
    out = io.BytesIO()
    img.crop((0, 0, width - cut, height) if side == "right" else (cut, 0, width, height)).save(out, "PNG")
    return out.getvalue()


def room_fine(before: str, after: bytes, side: str) -> bool:
    """Is the added part a real continuation: no straight line where it begins, not left grey, not a blur beside a sharp picture."""
    from PIL import Image, ImageChops, ImageStat

    if seam(before, after, side):
        return False
    w, h = Image.open(io.BytesIO(base64.b64decode(before.split(",", 1)[1]))).size
    img = Image.open(io.BytesIO(after)).convert("RGB")
    width, height = img.size
    old = min(width - 20, round(height * w / h))
    more = width - old
    new, beside = ((old, width), (max(0, old - more), old)) if side == "right" else ((0, more), (more, min(width, 2 * more)))
    part, next_to = (img.crop((a, 0, b, height)) for a, b in (new, beside))
    grey = sum(all(abs(c - 128) < 6 for c in p) for p in part.resize((50, 50)).getdata()) / 2500
    detail = lambda x: ImageStat.Stat(ImageChops.difference(x.crop((1, 0, x.width, x.height)), x.crop((0, 0, x.width - 1, x.height))).convert("L")).mean[0]
    return grey < 0.1 and (detail(next_to) < 2 or detail(part) > 0.2 * detail(next_to))


WHO = """Two pictures: before and after a change. The change that was asked for: {change}
1. "before": every person, animal and figure in the first picture from left to right, each with hair and clothes.
2. "after": the same for the second picture.
3. "gone": who of "before" is not in "after" any more, or almost completely covered. Empty when nobody.
4. "place": the second picture may show more of the surroundings. Is it still one and the same place everywhere, also behind the new one? "" when it is; else what does not fit ("indoor office furniture on the right, everybody else stands outside", "the left third is only a blur, the rest is sharp").
Answer with JSON only: {{"before": [], "after": [], "gone": [], "place": ""}}"""
LIMBS = """List the hands and paws that can be seen in this picture, paws first, at most ten. For each one:
"where": where it is in the picture, two words.
"above": what is directly at the wrist, right next to the hand: "fur", "bare skin", or the sleeve with its colour.
"body": who wears that sleeve or has that fur or skin: "person" or "character".
"end": what the hand itself is: "human hand", "paw" or "glove".
"pasted": true when a figure looks like a sticker laid over a photo: a flat drawing with a hard black outline next to real people. A character with volume, fur and shadows is fine.
Answer with JSON only: {"hands": [{"where": "", "above": "", "body": "", "end": ""}], "pasted": false}"""


# for the log, which holds no content
REASONS = {"somebody gone": " is gone", "background": "the background does not fit", "hand": "a paw where", "pasted": "flat sticker"}


def read_company(who: str, limbs: str) -> tuple:
    """(fine, what is wrong) from both looks; an unreadable one never spoils a picture."""

    def read(text: str) -> dict:
        m = re.search(r"\{.*\}", text or "", re.S)
        try:
            return json.loads(m.group(0)) if m else {}
        except ValueError:
            return {}

    first, seen = read(who), read(limbs)
    gone, place = first.get("gone"), first.get("place")
    said = lambda x: " ".join((x if isinstance(x, str) else json.dumps(x, ensure_ascii=False)).split())[:120]
    if isinstance(gone, list) and gone:
        return False, f"{said(gone[0]).rstrip('.')} is gone"
    if isinstance(place, str) and place.strip():
        return False, f"the background does not fit: {said(place)}"
    hands = seen.get("hands") if isinstance(seen.get("hands"), list) else []
    paw = next((h for h in hands if isinstance(h, dict) and h.get("end") == "paw" and h.get("body") == "person" and "fur" not in str(h.get("above")).lower()), None)
    if paw:
        return False, f"a paw where the person's own human hand belongs ({said(paw.get('where') or '')})"
    return (False, "the new one looks like a flat sticker laid over the photo") if seen.get("pasted") is True else (True, "")


def check_company(before: str, after: bytes, change: str, flat: bool, llama: str, email: str) -> tuple:
    """After somebody was added: is everybody else still there, does every hand fit its arm, does the new one belong into the scene."""

    def ask(content: list) -> str:
        body = {"model": CHAT_MODEL, "messages": [{"role": "user", "content": content}], "max_tokens": 1000, "temperature": 0, "chat_template_kwargs": {"enable_thinking": False}}
        return post(llama, body, os.environ.get("OPENAI_API_KEY", ""), 600, {"X-OpenWebUI-User-Email": email})["choices"][0]["message"]["content"]

    picture = lambda raw, side: {"type": "image_url", "image_url": {"url": upright(raw, side, "JPEG")}}
    who = ask([{"type": "text", "text": WHO.format(change=change)}, picture(base64.b64decode(before.split(",", 1)[1]), 768), picture(after, 768)])
    limbs = ask([picture(after, 1280), {"type": "text", "text": LIMBS}])
    return read_company(who, limbs.replace('"pasted": true', '"pasted": false') if flat else limbs)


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
        :param change: English, one to three sentences: exactly what changes and where, and that everything else stays the same. Several wishes at once all go into this one call, none left out (up to six sentences then); they are painted one after the other. With several photos describe each by what it shows: "Put the brown dog from the garden photo on the sofa in the living room photo, same light."
            A person's height: pass on the centimetres the user gave; taller or shorter in a finished picture: say which point of a neighbour the top of the head reaches (eyes, mouth, chin, shoulder), men count as 178 cm, women as 165 cm unless known.
        :param kind: "part" when something in it changes and the rest stays (default), "look" when the whole picture changes (style, season, time of day, light).
        :param look_up: ALWAYS filled when something is added or changed into something that exists in reality with looks of its own and the user did not upload it: product, car, building, logo, uniform, animal breed, plant variety, a known cartoon or game character. A description is never good enough. Full name with model and colour, for example "Apple MacBook Neo citrus". Never a real person: people come only from photos the user uploads. Else empty.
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
            fresh = pictures_of(newest)
            if not n and not fresh:
                return answer(False, "None of the pictures in this chat fits that description. Ask in one sentence which one is meant, for example the original or how many versions back.")
            # naming one of the photos just uploaded says which one changes, the others are still needed
            own = [every[n - 1], *(u for u in fresh if u != every[n - 1])] if n else fresh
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
        last_user = next((m for m in reversed(branch) if m.get("role") == "user"), {})
        # the picture from before the upload is always the one that changes
        fixed = bool(own[:1]) and own[0] not in pictures_of(last_user)
        look = (kind or "").strip().lower() == "look"
        email = user.get("email") or ""
        whole = [{"change": prompt, "only": only or "", "extra": True}]
        steps = whole
        if own and not look:
            extra = " or ".join([*(["one of the other uploaded photos"] if len(sources) > 1 else []), *([f"the web photo of {thing}"] if reference else [])])
            try:
                steps = await asyncio.to_thread(split_change, sources, prompt, said[-1], only or "", extra, g.LLAMA, email)
                # a real person among several uploads comes from one of them, never from the painter's fantasy
                for x in steps:
                    if len(sources) > 1 and (x.get("adds") or {}).get("style") == "same":
                        x["extra"] = True
                # a photo no step asks for would be lost
                if extra and not any(x["extra"] for x in steps):
                    steps = whole
                if len(steps) > 1 and len(sources) > 1 and not fixed:
                    main, _, _ = await asyncio.to_thread(plan_pictures, sources, prompt, said[-1], g.LLAMA, email)
                    sources, fixed = main_first(sources, prompt, main)[0], True
            except Exception as e:
                print(f"picture: no split, {type(e).__name__}", flush=True)
                steps = whole
        if sources or reference:
            model = g.pick(cat, "edit", EDITORS["look"] if look and len(sources) == 1 and not reference else EDITORS["part"], valves.edit_model)
        else:
            model = g.pick(cat, "generate", PAINTER, valves.generate_model)
        if model is None:
            return answer(False, "No picture model is installed. Say so.")
        size = size_of(shape)
        owner = await Users.get_user_by_id(user["id"])
        meta = {"chat_id": chat_id, "message_id": message_id}

        def effort(step: dict) -> str:
            several = step["extra"] and len(sources) + bool(reference) > 1
            return ("look" if model == EDITORS["look"] else "part2" if several else "part") if own else "make2" if reference else "make"

        def work(at: int) -> int:
            return sum(usual(effort(x)) for x in steps[at:])

        async def announce(what: str, at: int, seconds: int) -> int:
            wait = wait_before(await asyncio.to_thread(ask_queue))
            count = tx["step"].format(at + 1, len(steps)) if len(steps) > 1 else ""
            await emit("status", {"description": f"{tx[what]}{count}, {ready(lang, wait, seconds)}", "done": False})
            return wait

        async def make_room(at: int, photo: str, adds: dict) -> str | None:
            """The picture with more of the place on one side; None when that does not come out clean."""
            try:
                plain = await asyncio.to_thread(plain_room, photo, adds["side"])
                if not plain and not SIDE_RE.search(said[-1]):
                    other = "left" if adds["side"] == "right" else "right"
                    plain = await asyncio.to_thread(plain_room, photo, other)
                    if plain:
                        adds.update(side=other, scene=re.sub(r"\b(left|right)\b", lambda m: "left" if m.group(1) == "right" else "right", adds["scene"]))
                if plain:
                    print("picture: room, plain edge goes on", flush=True)
                    return plain
                grey = await asyncio.to_thread(widened, photo, adds["side"])
                if not grey:
                    return None
                job = {"prompt": ROOM.format(**adds), "negative": None, "size": size}
                for _ in range(TRIES):
                    await announce("room", at, usual("part") + work(at))
                    made = await g.run_comfy(request, owner, "edit", cat[model]["edit"], job, [grey], meta)
                    result = await g.file_bytes(FILE_RE.search(made[-1]["url"]).group(1), user["id"])
                    clean = await asyncio.to_thread(without_grey, photo, result, adds["side"])
                    fine = bool(clean) and await asyncio.to_thread(room_fine, photo, clean, adds["side"])
                    print(f"picture: room, {'fine' if fine else 'not fine'}", flush=True)
                    if fine:
                        return await self._load(g, made[-1]["url"], user["id"]) if clean == result else await asyncio.to_thread(upright, clean)
            except Exception as e:
                if "image_refused" in str(e) or "403" in str(e):
                    raise
                print(f"picture: room, {type(e).__name__}", flush=True)
            return None

        async def paint(at: int, photos: list) -> tuple:
            """One step on photos[0]: (files, came out, what is wrong, height missed)."""
            text, planned, swap, place, single = steps[at]["change"], False, None, None, None
            web = reference if steps[at]["extra"] else None
            if len(photos) > 1:
                try:
                    main, told, swap = await asyncio.to_thread(plan_pictures, photos, text, said[-1] if len(steps) == 1 else text, g.LLAMA, email)
                    # the chat model likes to dress somebody to match the group: clothes the user never named are planned again from the user's own words
                    if swap and len(steps) == 1 and CLOTHES_RE.search(swap["new"]) and not CLOTHES_RE.search(said[-1]):
                        again = await asyncio.to_thread(plan_pictures, photos, said[-1], said[-1], g.LLAMA, email)
                        if again[2] and again[0] == main:
                            main, told, swap = again
                    if fixed and main != 1:
                        raise ValueError("another picture was chosen")
                    if swap:
                        swap["new"] = main_first(photos, swap["new"], main)[1]
                    photos, text = main_first(photos, told, main)
                    planned = "Picture" in text
                except Exception:
                    swap = None
            if swap and not web:
                try:
                    place = await asyncio.to_thread(locate, photos[0], swap["old"], g.LLAMA, email)
                except Exception:
                    place = None
            # one of several gets other clothes: the editor likes to dress the neighbour as well
            one = " ".join(steps[at]["only"].split())[:200]
            if own and len(photos) == 1 and not web and one and not look and not REMOVE_RE.search(text) and not WHOLE_RE.search(f"{text} {one}"):
                try:
                    single = await asyncio.to_thread(locate, photos[0], one, g.LLAMA, email)
                except Exception:
                    single = None
            before, adds, wide = photos[:1], steps[at].get("adds"), None
            wish = text
            # somebody new: a person from another photo has its own plan already
            if own and adds and len(photos) == 1:
                if adds["side"]:
                    wide = await make_room(at, photos[0], adds)
                photos = [wide or photos[0]]
                known = bool(web) and adds["style"] != "same"
                text = add_text(text, {**adds, "style": "known"} if known else adds, bool(wide))
                planned = known
            if own and adds and adds["side"] and len(photos) > 1 and not swap:
                wide = await make_room(at, photos[0], adds)
                if wide:
                    photos = [wide, *photos[1:]]
                    room = f"There is free room on the {adds['side']} of the picture for them."
                    text = CAMERA_RE.sub(room, text, 1) if CAMERA_RE.search(text) else f"{text} {room}"
            given = [*photos, *([web["data"]] if web else [])]
            mode = "edit" if given else "generate"
            plain = cat[model][mode]
            gap = with_gap(plain, *place) if place else None
            entry = gap or (with_gap(plain, *single, cut=False) if single else None) or plain
            job = {"prompt": GAP.format(new=swap["new"].strip().rstrip(".")) if gap else text if own and planned and web else legend(text, len(given), thing if web else None, blank, planned), "negative": None, "size": size}
            others = await announce("change" if own else "make", at, work(at))
            print(f"picture: step {at + 1} of {len(steps)}, {len(given)} pictures, swap {bool(swap)}, place {bool(place)}, outline {bool(gap)}, one only {bool(single)}, new {bool(adds)}", flush=True)
            files, came_out, wrong = [], True, ""
            for attempt in range(TRIES if own else 1):
                if attempt:
                    others = await announce("again", at, work(at))
                begun = time.monotonic()
                try:
                    made = await g.run_comfy(request, owner, mode, on_blank(entry, size) if blank else entry, job, given or None, meta)
                except Exception:
                    if files:
                        break
                    raise
                files = made or files
                if made and not others:
                    remember(effort(steps[at]), time.monotonic() - begun)
                if not own or not made:
                    break
                try:
                    result = await g.file_bytes(FILE_RE.search(made[-1]["url"]).group(1), user["id"])
                    came_out, wrong = await asyncio.to_thread(check_change, photos[0] if wide else before[0], result, f"{swap['old']} is gone, in that place is now {swap['new']}" if gap else wish, g.LLAMA, email)
                    if came_out and adds and not swap:
                        came_out, wrong = await asyncio.to_thread(check_company, before[0], result, wish, adds["style"] == "flat", g.LLAMA, email)
                except Exception:
                    came_out, wrong = True, ""
                print(f"picture: try {attempt + 1}, check {'fine' if came_out else 'not fine: ' + next((k for k, v in REASONS.items() if v in wrong), 'the change')}", flush=True)
                if came_out:
                    break
                job = {**job, "prompt": f"{job['prompt']} Important, this went wrong before: {wrong or 'the change was not visible'}."}
            # painted into the gap a person takes over the old one's height, so a wanted height is a pass of its own
            short_of = False
            if files and came_out and gap and swap.get("height"):
                who = re.sub(r",?\s*\(?(from|in) Picture \d\)?", "", swap["new"]).strip().rstrip(".")
                way, _, height = swap["height"].strip().rstrip(".").rpartition(": ")
                way = "taller" if way.strip().lower() == "taller" else "shorter"
                taller = HEIGHT.format(who=who, way=way, height=height, size="larger" if way == "taller" else "smaller")
                await announce("size", at, usual("part") + work(at + 1))
                try:
                    swapped = await self._load(g, files[-1]["url"], user["id"])
                    resized = await g.run_comfy(request, owner, "edit", plain, {**job, "prompt": taller}, [swapped], meta)
                    result = await g.file_bytes(FILE_RE.search(resized[-1]["url"]).group(1), user["id"])
                    fits, _ = await asyncio.to_thread(check_change, swapped, result, taller, g.LLAMA, email)
                    files, short_of = (resized, False) if fits else (files, True)
                except Exception:
                    short_of = True
            return files, came_out, wrong, short_of

        started = time.monotonic()
        files, unsure, lost, short_of, wrong = [], [], [], False, ""
        for at, step in enumerate(steps):
            made, fine, why, missed = [], True, "", False
            try:
                now = [await self._load(g, files[-1]["url"], user["id"])] if files else sources[:1]
                if None in now:
                    raise RuntimeError("the picture of the step before is gone")
                made, fine, why, missed = await paint(at, [*now, *(sources[1:] if step["extra"] else [])])
            except Exception as e:
                if "image_refused" in str(e) or "403" in str(e):
                    await emit("status", {"description": tx["refused"], "done": True})
                    return answer(False, "Refused by the picture rules. Say so briefly.")
            if not made:
                lost.append(step["change"])
                continue
            files, short_of = made, short_of or missed
            if not fine:
                unsure.append(step["change"])
                wrong = why
        if not files:
            await emit("status", {"description": tx["failed"], "done": True})
            return answer(False, "Making the picture failed. Say so and offer to try again.")

        if message_id:
            MADE.setdefault(message_id, []).append((((cat[model] or {}).get("label") or model).split(" (")[0], time.monotonic() - started))
            while len(MADE) > 500:
                MADE.pop(next(iter(MADE)))
        shown = [{"type": "image", **f} for f in files]
        shown = await Chats.add_message_files_by_id_and_message_id(chat_id, message_id, shown) or shown
        await emit("chat:message:files", {"files": shown})
        await emit("status", {"description": tx["done"], "done": True})
        if len(steps) > 1 and (unsure or lost):
            parts = ([f"The automatic check was not satisfied here, but it is sometimes wrong: {' / '.join(unsure)}"] if unsure else []) + ([f"This could not be painted and is missing: {' / '.join(lost)}"] if lost else [])
            return answer(False, f"The picture is visible to the user. It was painted in {len(steps)} steps. {' '.join(parts)} Say in one or two short sentences which wish that is, ask the user to look, and offer to do it again on this picture. Do not call the tool again.")
        if unsure:
            return answer(False, f"The picture is visible to the user. The automatic check was not satisfied, also not at the second try ({wrong or 'change not visible'}), but it is sometimes wrong. Say in one or two short sentences what may not be right and ask the user to look; if it is wrong, other words or smaller steps help. Do not claim it worked, do not claim it failed, do not call the tool again.")
        return answer(True, SHOWN + (start_note(branch, own[0]) if own else "") + (NOT_FOUND if missing else "") + (" The swap worked, but the height could not be adjusted: say that in the sentence." if short_of else ""))

    async def _load(self, g, url: str, user_id: str) -> str | None:
        data = await g.url_bytes(url, user_id)
        return await asyncio.to_thread(upright, data) if data else None
