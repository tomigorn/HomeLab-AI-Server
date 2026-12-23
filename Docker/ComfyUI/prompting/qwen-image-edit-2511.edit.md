## Model: Qwen-Image-Edit-2511 (changing an uploaded photo)
How this setup runs it: fp8 with the Lightning 8-step LoRA, CFG 1: **no negative prompt**, everything goes into the instruction.

- Write one direct instruction in English: the change, then what to keep ("Replace the grey sky with a warm sunset; keep the buildings, people and their faces exactly as they are").
- Very good at keeping identity and untouched areas: say explicitly what must not change, it follows that well.
- Very good at text: to change writing, quote old and new text exactly ("Replace the text "SALE" with "NEW" in the same font and colour").
- Refer to objects by what they look like ("the red mug on the desk"). For adding things, say where, how big and in which light ("Add a small black cat sitting on the windowsill on the right, lit by the same window light").
- Style transfer works ("Make it look like a 1970s film photo with faded colours and grain").
- One topic per edit works best; for many changes do several edits.
- Because of the 8-step speed-up, very fine details (small faces in the background, tiny text) can get softer: keep edits focused.
