#!/usr/bin/env python3
"""Owner's pick page for the image bake-off (Claude-Mockups, interactive answer).

fastpi: python3 pickpage.py <bakeoff dir copied from ai-server> <www/<demo> dir> <token> <gen pick> <edit pick> <why gen> <why edit>
"""
import html
import json
import os
import sys

from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bakeoff import CANDIDATES, EDITS, PROMPTS, SOURCES  # noqa: E402

LABEL = {"flux2-klein-4b": "FLUX.2 klein 4B", "chroma1-hd": "Chroma1-HD", "qwen-image-edit-2511": "Qwen-Image-Edit-2511"}
NOTE = {
    "flux2-klein-4b": "Black Forest Labs · Apache 2.0 · 4 steps (distilled) · makes and edits",
    "chroma1-hd": "lodestones · Apache 2.0 · 26 steps · no safety alignment · makes only",
    "qwen-image-edit-2511": "Alibaba Qwen · Apache 2.0 · fp8 + Lightning 4 steps, half in RAM · edits only",
}


def jpg(src, dst, width=1024):
    im = Image.open(src).convert("RGB")
    if im.width > width:
        im = im.resize((width, round(im.height * width / im.width)), Image.LANCZOS)
    im.save(dst, "JPEG", quality=86, optimize=True)
    return os.path.basename(dst)


def numbers(results, wh):
    rows = []
    for r in results:
        rows.append(
            f"<tr><td>{LABEL[r['model']]}</td><td>{r['task']}</td><td><b>{r['per_image_median_s']:.0f} s</b></td>"
            f"<td>{r['cold_ssd_s']:.0f} s</td><td>{r['vram_peak_mib'] / 1024:.1f} GB</td><td>{wh.get(r['task'] + ':' + r['model'], '–')}</td><td>{r['files_gb']:.0f} GB</td></tr>"
        )
    return "\n".join(rows)


def main():
    src, www, token, gen_pick, edit_pick, why_gen, why_edit = sys.argv[1:8]
    wh = json.loads(sys.argv[8]) if len(sys.argv) > 8 else {}
    # the page's answer id for the Claude-Mockups inbox, not a credential
    answer_attr = f'data-claude-token="{token}"'  # leak-check: ok
    os.makedirs(os.path.join(www, "img"), exist_ok=True)
    results = [json.load(open(os.path.join(src, f"results-{t}-{m}.json"))) for t in ("generate", "edit") for m in CANDIDATES[t]]
    img = lambda *p: "img/" + jpg(os.path.join(src, *p), os.path.join(www, "img", "-".join(p).replace("/", "-").replace(".png", ".jpg")))  # noqa: E731

    gen_rows = []
    for name, text in PROMPTS:
        cells = "".join(f'<figure><a href="{(u := img("generate", m, name + ".png"))}"><img src="{u}" loading="lazy"></a><figcaption>{LABEL[m]}</figcaption></figure>' for m in CANDIDATES["generate"])
        gen_rows.append(f'<div class="row"><p class="prompt">{html.escape(text)}</p><div class="grid g2">{cells}</div></div>')
    edit_rows = []
    for name, source, text in EDITS:
        s = img("sources", source + ".png")
        cells = f'<figure><a href="{s}"><img src="{s}" loading="lazy"></a><figcaption>original (made locally)</figcaption></figure>'
        cells += "".join(f'<figure><a href="{(u := img("edit", m, name + ".png"))}"><img src="{u}" loading="lazy"></a><figcaption>{LABEL[m]}</figcaption></figure>' for m in CANDIDATES["edit"])
        edit_rows.append(f'<div class="row"><p class="prompt">✏️ {html.escape(text)}</p><div class="grid g3">{cells}</div></div>')

    def option(group, m, pick, why):
        star = f'<span class="star">⭐ recommended, already built: {html.escape(why)}</span>' if m == pick else ""
        return f'<div class="option" data-choice="{group}-{m}"><b>{LABEL[m]}</b><span class="sub">{NOTE[m]}</span>{star}</div>'

    page = f"""<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Image model pick</title>
<link rel="stylesheet" href="/_assets/answer.css">
<style>
body{{font-family:system-ui,-apple-system,Segoe UI,Roboto,sans-serif;max-width:1100px;margin:2rem auto;padding:0 1rem;color:#0f172a}}
h1{{font-size:1.5rem}} h2{{margin-top:2.2rem}} .lead{{opacity:.8}}
table{{border-collapse:collapse;font-size:.9rem;margin:1rem 0}} td,th{{border:1px solid #e2e8f0;padding:.35rem .6rem;text-align:left}}
.row{{margin:1.4rem 0}} .prompt{{font-size:.9rem;opacity:.85;margin:.2rem 0 .5rem}}
.grid{{display:grid;gap:.6rem}} .g2{{grid-template-columns:1fr 1fr}} .g3{{grid-template-columns:1fr 1fr 1fr}}
figure{{margin:0}} img{{width:100%;border-radius:8px;display:block}} figcaption{{font-size:.8rem;text-align:center;opacity:.75}}
.options{{display:grid;gap:.6rem;margin:1rem 0}} .option{{border:1px solid #e2e8f0;border-radius:12px;padding:.8rem 1rem;display:flex;flex-direction:column;gap:.2rem;cursor:pointer}}
.sub{{font-size:.85rem;opacity:.75}} .star{{font-size:.85rem;color:#a16207}}
textarea{{width:100%;min-height:4rem}} .bar{{display:flex;gap:1rem;align-items:center;margin:1rem 0 3rem}}
@media (max-width:700px){{.g3{{grid-template-columns:1fr 1fr}}}}
</style></head>
<body {answer_attr}>
<h1>🎨 Which image model for the chat?</h1>
<p class="lead">Same prompts, same seed, on the RTX 3060 at home. Nothing left the house. The ⭐ picks are already being built in; if you pick differently, the model is switched (one command, also later: <code>sudo ai-image-model set generate|edit &lt;name&gt;</code>).</p>
<table><tr><th>Model</th><th>Task</th><th>Time per image in the chat</th><th>First image after boot</th><th>GPU memory peak</th><th>Energy per image (wall)</th><th>Disk</th></tr>
{numbers(results, wh)}
</table>
<p class="lead">Measured 2026-12-17 on the RTX 3060, power-limited to 150 W. "In the chat" includes loading the model from RAM every time (the chat AI hands the GPU over; its own reload adds ~7 s for the next chat). Images 1024×1024, same seed.</p>

<h2>1. Make new images</h2>
{"".join(gen_rows)}
<div class="options" data-options>
{option("gen", CANDIDATES["generate"][0], gen_pick, why_gen)}
{option("gen", CANDIDATES["generate"][1], gen_pick, why_gen)}
</div>

<h2>2. Change uploaded photos</h2>
{"".join(edit_rows)}
<div class="options" data-options>
{option("edit", CANDIDATES["edit"][0], edit_pick, why_edit)}
{option("edit", CANDIDATES["edit"][1], edit_pick, why_edit)}
</div>

<h2>Note (optional)</h2>
<textarea data-note placeholder="anything else, e.g. 'faster matters more than quality'"></textarea>
<div class="bar"><button data-confirm disabled>Confirm</button><span data-indicator></span></div>
<script src="/_assets/answer.js" defer></script>
</body></html>"""
    open(os.path.join(www, "index.html"), "w").write(page)
    print("page written:", os.path.join(www, "index.html"))


if __name__ == "__main__":
    main()
