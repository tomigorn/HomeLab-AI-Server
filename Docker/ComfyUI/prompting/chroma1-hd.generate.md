## Model: Chroma1-HD (new images)
How this setup runs it: 26 steps, CFG 3.5, T5 text encoder. **The negative prompt is used**, and what you write in `negative:` REPLACES the built-in list. So always start `negative:` with
`low quality, ugly, unfinished, out of focus, deformed, disfigure, blurry, smudged, restricted palette, flat colors`
and add the specific things to avoid after it.

- The model understands long, detailed natural-language descriptions well (T5): write full sentences, 60-150 words. It was also trained on tag-style captions, so a short tail of style keywords after the prose is fine.
- Order: subject and action first, then setting, composition and camera, then style, medium, lighting, colour palette.
- It has no safety tuning and no strong house style: it does what is written. Be explicit about the style ("professional DSLR photograph", "oil painting with visible brush strokes", "flat vector illustration"), otherwise the look is random.
- Photorealism: describe it like a photographer ("85 mm portrait, f/1.8, soft window light from the left, natural skin texture with pores, subtle film grain"). Add "plastic skin, airbrushed, overly smooth, CGI, 3d render" to the negative when realism matters.
- Negative is the place for what must not appear (with CFG 3.5 it really works): "extra fingers, extra limbs, text, watermark, signature" etc. Do not put negations into the positive prompt.
- Text rendering is weaker than FLUX: keep any written words very short and in double quotes, or avoid text.
- Anatomy: hands and complex poses fail more often than in FLUX. Prefer poses where hands are relaxed, partly hidden or holding a simple object; describe them ("hands resting on the table").
- Slow model (about 3 minutes per image): get the prompt right the first time rather than relying on retries.
