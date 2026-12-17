# Runs inside the comfyui container (stdin of `docker exec -i comfyui python -`), every minute from ai-comfy-cleanup.timer.
# When ComfyUI is idle: deletes inputs (uploaded photos), outputs and temp files older than AGE seconds, then clears its job history (prompt texts) once no file is left.
# Open WebUI copies each result into its encrypted volume as soon as the job is done, so ComfyUI's copies are not needed after that; deleting a chat then removes the only copy (purge.py --deleted).
# Logs counts only, never names or prompts.
import json
import os
import time
import urllib.request

API = "http://127.0.0.1:8188"
DIRS = ["/work/output", "/work/input", "/work/temp"]
AGE = 120


def call(path, body=None):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(API + path, data=data, headers={"Content-Type": "application/json"}, method="GET" if body is None else "POST")
    with urllib.request.urlopen(req, timeout=10) as resp:
        raw = resp.read()
    return json.loads(raw) if raw else None


def busy():
    q = call("/queue")
    return bool(q.get("queue_running") or q.get("queue_pending"))


def main():
    if busy():
        return
    cutoff = time.time() - AGE
    removed = left = 0
    for folder in DIRS:
        for root, _, names in os.walk(folder):
            for name in names:
                path = os.path.join(root, name)
                if os.path.getmtime(path) < cutoff:
                    os.remove(path)
                    removed += 1
                else:
                    left += 1
    jobs = 0
    # a job that just finished still has young files: its history stays until they are gone too
    if not left and not busy():
        jobs = len(call("/history") or {})
        if jobs:
            call("/history", {"clear": True})
    if removed or jobs:
        print(f"<5>comfyui cleanup: files={removed} jobs={jobs}", flush=True)


main()
