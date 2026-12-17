#!/usr/bin/env python3
"""Load cost per image job as the gate runs it (models freed after every job), direct to ComfyUI, fresh seed each time.

ai-server: python3 loadtest.py <model> <generate|edit> [runs]
"""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bakeoff as b  # noqa: E402

model, task = sys.argv[1], sys.argv[2]
runs = int(sys.argv[3]) if len(sys.argv) > 3 else 3
out = "/srv/bulk/ai/image-bakeoff/loadtest"
os.makedirs(out, exist_ok=True)
times = []
for i in range(runs):
    g = b.workflow(model, task)
    b.set_text(g, b.PROMPTS[0][1] if task == "generate" else b.EDITS[0][2])
    b.set_seed(g, 1000 + i + int(time.time()) % 1000)
    if task == "edit":
        g["image"]["inputs"]["image"] = b.upload(os.path.join("/srv/bulk/ai/image-bakeoff/sources", b.EDITS[0][1] + ".png"), gate=False)
    b.free()
    times.append(round(b.run(g, os.path.join(out, f"{model}-{i}.png"), gate=False), 1))
print(json.dumps({"model": model, "task": task, "freed_each_job_s": times}))
