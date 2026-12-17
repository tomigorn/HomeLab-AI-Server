// Owner-only check (spec docs/specs/image-generation.md item 8) as the canary (a plain ai-users member): no image preset in the model list (what the picker shows), no image button, the image API refused; screenshot of the new chat.
// fastpi, ~/HomeLab-AI-Server (canary-enable + canary-groups add ai-users first, remove/disable after): node Docker/ComfyUI/browser-test/canary.cjs <shots-dir>
const { chromium, login, IP } = require("../../AI-Status/browser-test/lib.cjs");
const fs = require("node:fs");
const OUT = process.argv[2] || "/home/pi/.cache/claude-work/image-gen/shots";
fs.mkdirSync(OUT, { recursive: true });
let fails = 0;
const check = (ok, msg) => { console.log(`${ok ? "PASS" : "FAIL"} ${msg}`); if (!ok) fails++; };

(async () => {
  const browser = await chromium.launch({ args: [`--host-resolver-rules=MAP ai.holy-grail.ch ${IP}, MAP sso.holy-grail.ch ${IP}`] });
  const st = `${OUT}/state.json`;
  await login(browser, st);
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1, storageState: st });
  const page = await ctx.newPage();
  try {
    await page.goto("https://ai.holy-grail.ch/", { waitUntil: "domcontentloaded" });
    await page.locator("#chat-input").first().waitFor({ timeout: 30000 });
    const api = await page.evaluate(async () => {
      const tok = localStorage.token;
      const h = { Authorization: `Bearer ${tok}`, "Content-Type": "application/json" };
      const models = await (await fetch("/api/models", { headers: h })).json();
      const gen = await fetch("/api/v1/images/generations", { method: "POST", headers: h, body: JSON.stringify({ prompt: "a red barn" }) });
      const edit = await fetch("/api/v1/images/edit", { method: "POST", headers: h, body: JSON.stringify({ prompt: "x", image: "data:image/png;base64,AA==" }) });
      const cfg = await fetch("/api/v1/images/config", { headers: h });
      return { ids: (models.data || []).map((m) => m.id), gen: gen.status, edit: edit.status, cfg: cfg.status };
    });
    check(api.ids.length > 0 && !api.ids.some((id) => id.startsWith("image")), `model list without image presets: ${api.ids.join(", ")}`);
    check(api.gen === 403 || api.gen === 401, `POST /api/v1/images/generations refused (${api.gen})`);
    check(api.edit === 403 || api.edit === 401, `POST /api/v1/images/edit refused (${api.edit})`);
    check(api.cfg === 403 || api.cfg === 401, `GET /api/v1/images/config refused (${api.cfg})`);
    await page.screenshot({ path: `${OUT}/canary-1-new-chat.png` });
    const input = await page.locator("#message-input-container, form").first().innerText().catch(() => "");
    const imageButton = await page.locator('button[aria-label*="mage" i], button:has-text("Image")').count();
    check(imageButton === 0, `no image button at the chat input (${imageButton} found)${input ? "" : ""}`);
    // the model picker lists exactly /api/models (checked above); its markup changes between versions, so it is not clicked here
  } finally {
    await browser.close();
  }
  console.log(fails ? `FAILED (${fails})` : "all ok");
  process.exit(fails ? 1 : 0);
})();
