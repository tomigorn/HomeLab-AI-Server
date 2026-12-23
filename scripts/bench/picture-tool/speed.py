"""Seconds per picture for model variants, through the real gate (llama unloads, ComfyUI runs, the card goes back). Runs inside the open-webui container.
python speed.py <cases.json> <out dir>   cases: [{name, workflow (path), set: {node: {input: value}}, images: [paths], prompt, prompt_node, prompt_key}]; pictures land in <out dir>"""
import asyncio
import base64
import json
import os
import random
import sys
import time
import uuid

sys.path.insert(0, "/app/backend")
GATE = "http://172.30.10.10:8188"
KEY = os.environ["OPENAI_API_KEY"]


async def one(c: dict, out: str) -> None:
    from open_webui.routers.images import get_image_data, get_image_file_item
    from open_webui.utils.images.comfyui import ComfyUICreateImageForm, ComfyUIWorkflow, comfyui_create_image, comfyui_upload_image

    wf = json.load(open(c["workflow"]))
    for node, inputs in (c.get("set") or {}).items():
        if inputs is None:
            wf.pop(node)
            for other in wf.values():
                other["inputs"] = {k: v for k, v in other["inputs"].items() if not (isinstance(v, list) and v[:1] == [node])}
        else:
            wf.setdefault(node, {"inputs": {}})
            wf[node].update({k: v for k, v in inputs.items() if k == "class_type"})
            wf[node]["inputs"].update({k: v for k, v in inputs.items() if k != "class_type"})
    for node, path in zip([n for n in wf if wf[n]["class_type"] == "LoadImage"], c.get("images") or []):
        data = "data:image/png;base64," + base64.b64encode(open(path, "rb").read()).decode()
        item = get_image_file_item(data)
        wf[node]["inputs"]["image"] = (await comfyui_upload_image(item, GATE, KEY))["name"]
    wf[c.get("prompt_node", "prompt")]["inputs"][c.get("prompt_key", "text")] = c["prompt"]
    for n in wf.values():
        for k in ("seed", "noise_seed"):
            if k in n["inputs"]:
                n["inputs"][k] = c.get("seed", random.randint(0, 2**40))
    form = ComfyUICreateImageForm(workflow=ComfyUIWorkflow(workflow=json.dumps(wf), nodes=[]), prompt=c["prompt"], width=1024, height=1024, n=1)
    t = time.monotonic()
    res = await comfyui_create_image(None, form, str(uuid.uuid4()), GATE, KEY)
    s = time.monotonic() - t
    urls = [i["url"] for i in (res or {}).get("data", []) if "type=output" in i["url"]] or [i["url"] for i in (res or {}).get("data", [])]
    if urls:
        data, _ = await get_image_data(urls[0], {"Authorization": f"Bearer {KEY}"}, trusted_base_url=GATE)
        open(f"{out}/{c['name']}.png", "wb").write(data)
    print(f"{c['name']:<28} {s:6.1f} s {'' if urls else 'FAILED'}", flush=True)


async def main():
    os.makedirs(sys.argv[2], exist_ok=True)
    for c in json.load(open(sys.argv[1])):
        for _ in range(c.get("times", 1)):
            await one(c, sys.argv[2])


asyncio.run(main())
