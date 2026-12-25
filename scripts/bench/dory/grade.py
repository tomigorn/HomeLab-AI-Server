"""Inside the evalplus image. problems: every 4th problem to stdout. pad <dir>: answers.json to samples.jsonl. sum <dir>: one result line."""
import json
import sys

from evalplus.data import get_human_eval_plus


def load(name):
    with open(f"{sys.argv[2]}/{name}") as f:
        return json.load(f)


what = sys.argv[1]
if what == "problems":
    print(json.dumps({k: v["prompt"] for k, v in list(get_human_eval_plus().items())[::4]}))
elif what == "pad":
    from evalplus.sanitize import sanitize

    got = {a["task_id"]: a["answer"] for a in load("answers.json")}
    with open(f"{sys.argv[2]}/samples.jsonl", "w") as f:
        for k, v in get_human_eval_plus().items():
            f.write(json.dumps({"task_id": k, "solution": sanitize(got[k], v["entry_point"]) if got.get(k) else ""}) + "\n")
else:
    ids = {a["task_id"] for a in load("answers.json")}
    res = [v[0] for k, v in load("samples_eval_results.json")["eval"].items() if k in ids]
    base = sum(v["base_status"] == "pass" for v in res)
    plus = sum(v["base_status"] == v["plus_status"] == "pass" for v in res)
    t = load("took.json")
    print(f"solved {base}/{len(ids)}, strict {plus}/{len(ids)}, {t['tokens']} tokens each, {t['cut']} cut off, {t['errors']} errors, {t['seconds']} s for all")
