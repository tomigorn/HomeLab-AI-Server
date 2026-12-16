# evalplus gen.py with a thinking budget: BENCH_EXTRA_BODY (JSON) goes into every request body. Mounted next to /home/ai/bench/evalplus/gen.py.
import json
import os
import runpy

import openai.resources.chat.completions as cc

EXTRA = json.loads(os.environ.get("BENCH_EXTRA_BODY", "{}"))
_create = cc.Completions.create


def create(self, *a, **kw):
    kw["extra_body"] = {**(kw.get("extra_body") or {}), **EXTRA}
    return _create(self, *a, **kw)


cc.Completions.create = create
runpy.run_path("/gen.py", run_name="__main__")
