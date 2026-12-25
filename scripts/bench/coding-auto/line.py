"""One result line of samples.sh: python3 line.py <run dir> <sample> <way> <seconds> <exit code>"""
import json
import re
import sys

d, sample, way, secs, code = sys.argv[1:]


def text(name):
    with open(f"{d}/{name}") as f:
        return f.read()


grade = text("grade.log")
good = len(re.findall(r"^test .* ok$|\.\.\. ok$|^ok \d", grade, re.M))
bad = len(re.findall(r"^test .* FAILED$|\.\.\. (?:FAIL|ERROR)$|^not ok", grade, re.M))
steps = 0
for line in text("cline.jsonl").splitlines():
    try:
        steps += (json.loads(line).get("event") or {}).get("type") == "iteration_start"
    except ValueError:
        pass
hidden = f"{good}/{good + bad}" if good + bad else "does not build"
print(f"{sample:16} {way:7} hidden {hidden:15} {int(secs) // 60:3} min {steps:3} steps  exit {code}  {' '.join(re.findall('clippy: .*', grade))}  [{'; '.join(x[8:] for x in text('way.log').splitlines())}]", flush=True)
