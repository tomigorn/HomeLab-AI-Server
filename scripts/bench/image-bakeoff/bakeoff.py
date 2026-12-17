#!/usr/bin/env python3
"""Image model bake-off on ai-server: time per image, load time SSD->VRAM and RAM->VRAM, VRAM peak.

Jobs go through the queue's image gate as background (the real chat flow: llama unloads, the image, ComfyUI frees the card);
two direct runs per model afterwards separate pure generation from loading.
ai-server (nothing else on the AI): python3 bakeoff.py <out-dir> [sources|generate|edit|all] [model]
"""
import json
import os
import subprocess
import sys
import threading
import time
import urllib.parse
import urllib.request
import uuid

COMFY = os.environ.get("COMFY_URL", "http://172.30.12.10:8188")
GATE = os.environ.get("GATE_URL", "http://172.30.10.10:8188")
KEY_FILE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../../Docker/Llama-Cpp/secrets/api-keys")
HERE = os.path.dirname(os.path.abspath(__file__))
WORKFLOWS = os.path.join(HERE, "../../../Docker/ComfyUI/workflows")
MODELS = os.environ.get("MODELS_DIR", "/srv/models/comfyui")
SEED = 42

PROMPTS = [
    ("fisherman", "Photorealistic portrait of an elderly fisherman with a weathered face and a grey beard, mending a fishing net on a wooden dock at golden hour, shallow depth of field, 85mm lens"),
    ("village", "Photograph of a small Swiss alpine village in winter at dusk, warm light in the chalet windows, snow-covered fir trees, a steep snowy mountain peak behind, clear blue hour sky"),
    ("breakfast", "Overhead photo of a rustic wooden breakfast table: two croissants, a ceramic cup of coffee, a bowl of fresh berries, morning sunlight through a window casting soft shadows"),
    ("fox", "Watercolor illustration of a red fox curled up asleep in a forest clearing among orange autumn leaves, soft washes, visible paper texture"),
    ("sign", "A vintage hand-painted wooden shop sign that reads \"FRESH BREAD DAILY\" above the door of a small bakery on a cobblestone street, morning light"),
    ("rain", "Cinematic photo of a neon-lit city street at night in heavy rain, neon signs reflected in puddles, a lone person walking with a transparent umbrella, moody"),
]
SOURCES = [
    ("lake", "Amateur smartphone photo of a calm lake with a wooden pier and forested mountains under a flat grey overcast sky, daytime, natural colors"),
    ("bench", "Amateur smartphone photo of two friends, a man on the left and a woman on the right, sitting side by side on a park bench in an autumn park, both smiling at the camera"),
    ("promenade", "Amateur smartphone photo of an empty wooden bench on a seaside promenade on a sunny day, the sea and a few boats in the background"),
]
EDITS = [
    ("sky", "lake", "Replace the grey sky with a dramatic orange and pink sunset sky. Keep the lake, pier and mountains unchanged, with matching warm light."),
    ("remove", "bench", "Remove the man on the left. Fill in the bench and the park behind him naturally. Keep the woman exactly as she is."),
    ("add", "promenade", "Add an elderly woman sitting on the bench, reading a newspaper. Keep everything else unchanged."),
]
CANDIDATES = {
    "generate": ["flux2-klein-4b", "chroma1-hd"],
    "edit": ["flux2-klein-4b", "qwen-image-edit-2511"],
}


def key():
    with open(KEY_FILE) as f:
        return f.readline().strip()


def req(path, data=None, ctype="application/json", gate=False):
    headers = {"Content-Type": ctype} if data else {}
    if gate:
        headers.update({"Authorization": "Bearer " + key(), "X-Queue-Class": "background", "X-Queue-User": "image-bakeoff"})
    r = urllib.request.Request((GATE if gate else COMFY) + path, data=data, headers=headers)
    with urllib.request.urlopen(r, timeout=1800) as resp:
        return resp.read()


def post_json(path, obj, gate=False):
    return json.loads(req(path, json.dumps(obj).encode(), gate=gate) or b"{}")


def workflow(model, task):
    with open(os.path.join(WORKFLOWS, f"{model}.{task}.json")) as f:
        return json.load(f)


def model_files(g):
    keys = {"unet_name": "diffusion_models", "clip_name": "text_encoders", "vae_name": "vae"}
    for node in g.values():
        for k, folder in keys.items():
            if k in node["inputs"]:
                yield os.path.join(MODELS, folder, node["inputs"][k])


def evict(paths):
    """Drop only these files from the page cache (llama's cached weights stay)."""
    for p in paths:
        fd = os.open(p, os.O_RDONLY)
        try:
            os.fsync(fd)
            os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
        finally:
            os.close(fd)


def free():
    req("/free", json.dumps({"unload_models": True, "free_memory": True}).encode())
    time.sleep(3)


def upload(path, gate=True):
    boundary = uuid.uuid4().hex
    name = os.path.basename(path)
    with open(path, "rb") as f:
        body = (f"--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"{name}\"\r\nContent-Type: image/png\r\n\r\n").encode() + f.read() + f"\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"overwrite\"\r\n\r\ntrue\r\n--{boundary}--\r\n".encode()
    return json.loads(req("/upload/image", body, f"multipart/form-data; boundary={boundary}", gate=gate))["name"]


def run(g, out_path, gate=True):
    t0 = time.monotonic()
    pid = post_json("/prompt", {"prompt": g, "client_id": "bakeoff"}, gate=gate)["prompt_id"]
    while True:
        h = json.loads(req(f"/history/{pid}"))
        if pid in h:
            st = h[pid].get("status", {})
            if st.get("status_str") == "error":
                raise RuntimeError(json.dumps(st)[:2000])
            if st.get("completed"):
                break
        time.sleep(0.1)
    dt = time.monotonic() - t0
    img = h[pid]["outputs"]["save"]["images"][0]
    q = urllib.parse.urlencode({"filename": img["filename"], "subfolder": img["subfolder"], "type": img["type"]})
    with open(out_path, "wb") as f:
        f.write(req(f"/view?{q}"))
    return dt


class VramPeak:
    def __enter__(self):
        self.peak, self.stop = 0, False
        self.p = subprocess.Popen(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits", "-lms", "200"], stdout=subprocess.PIPE, text=True)
        self.t = threading.Thread(target=self._read, daemon=True)
        self.t.start()
        return self

    def _read(self):
        for line in self.p.stdout:
            try:
                self.peak = max(self.peak, int(line.strip()))
            except ValueError:
                pass

    def __exit__(self, *a):
        self.p.terminate()
        self.t.join(2)


def vram_used():
    return int(subprocess.check_output(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"], text=True).strip())


def set_text(g, text):
    node = g["prompt"]["inputs"]
    node["text" if "text" in node else "prompt"] = text


def set_seed(g, seed):
    if "noise" in g:
        g["noise"]["inputs"]["noise_seed"] = seed
    else:
        g["sample"]["inputs"]["seed"] = seed


def measure(model, task, items, out):
    """items: list of (name, text, source image or None)"""
    os.makedirs(out, exist_ok=True)
    base = workflow(model, task)
    files = list(model_files(base))

    def job(text, src, seed=SEED):
        g = json.loads(json.dumps(base))
        set_text(g, text)
        set_seed(g, seed)
        if src:
            g["image"]["inputs"]["image"] = upload(src)
        return g

    free()
    evict(files)
    res = {"model": model, "task": task, "images": {}}
    with VramPeak() as vp:
        name, text, src = items[0]
        # through the gate: every job loads the model (RAM -> VRAM) and frees the card afterwards, as in the chat
        res["cold_ssd_s"] = run(job(text, src), os.path.join(out, f"_cold-{name}.png"))
        for name, text, src in items:
            res["images"][name] = run(job(text, src), os.path.join(out, f"{name}.png"))
        # direct, right after (llama is still unloaded): first run loads from RAM, second is pure generation
        name, text, src = items[0]
        # other seeds: ComfyUI would answer the same job from its cache
        res["direct_first_s"] = run(job(text, src, SEED + 1), os.path.join(out, f"_direct1-{name}.png"), gate=False)
        res["gen_s"] = run(job(text, src, SEED + 2), os.path.join(out, f"_direct2-{name}.png"), gate=False)
    flow = sorted(res["images"].values())
    res["per_image_median_s"] = flow[len(flow) // 2]
    res["per_image_min_s"], res["per_image_max_s"] = flow[0], flow[-1]
    res["load_ssd_s"] = round(res["cold_ssd_s"] - res["gen_s"], 1)
    res["load_ram_s"] = round(res["direct_first_s"] - res["gen_s"], 1)
    res["vram_peak_mib"] = vp.peak
    res["files_gb"] = round(sum(os.path.getsize(f) for f in files) / 1e9, 2)
    free()
    print(json.dumps(res), flush=True)
    return res


def main():
    out = sys.argv[1]
    what = sys.argv[2] if len(sys.argv) > 2 else "all"
    only = sys.argv[3] if len(sys.argv) > 3 else None
    os.makedirs(out, exist_ok=True)
    src_dir = os.path.join(out, "sources")
    if what in ("sources", "all"):
        measure("flux2-klein-4b", "generate", [(n, t, None) for n, t in SOURCES], src_dir)
    for task in ("generate", "edit"):
        if what not in (task, "all"):
            continue
        for m in CANDIDATES[task]:
            if only and m != only:
                continue
            if task == "generate":
                items = [(n, t, None) for n, t in PROMPTS]
            else:
                items = [(n, t, os.path.join(src_dir, f"{s}.png")) for n, s, t in EDITS]
            r = measure(m, task, items, os.path.join(out, task, m))
            with open(os.path.join(out, f"results-{task}-{m}.json"), "w") as f:
                json.dump(r, f, indent=1)

if __name__ == "__main__":
    main()
