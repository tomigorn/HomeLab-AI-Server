// Fair queue canary check (spec docs/specs/fair-queue.md item 8): a real chat through the page while others fill the queue; the pill must show the canary's own place, the panel "Your requests", the status JSON only the viewer's own numbers; the answer must arrive; the test chat is deleted.
// Others = blockers started on ai-server by the caller before this runs (BLOCKERS_STARTED=1). Usage: node queue.cjs <shots-dir>
const { chromium, devices, login, IP } = require("./lib.cjs");
const fs = require("node:fs");
const OUT = process.argv[2] || "/home/pi/.cache/claude-work/fair-queue/shots";
fs.mkdirSync(OUT, { recursive: true });
let fails = 0;
const check = (ok, msg) => { console.log(`${ok ? "PASS" : "FAIL"} ${msg}`); if (!ok) fails++; };
const ALLOWED = new Set(["state", "running", "waiting", "wait_s", "model", "model_id", "switching_to", "work", "benchmark_series", "gpu", "load_pct", "vram_used_gib", "vram_total_gib", "cpu_pct", "cpu_cores", "ram", "programs_gib", "cache_gib", "free_gib", "total_gib", "speed", "read_tok_s", "write_tok_s", "updated", "mine", "position"]);
const keys = (o, out = []) => { if (o && typeof o === "object") for (const [k, v] of Object.entries(o)) { if (!Array.isArray(o)) out.push(k); keys(v, out); } return out; };

(async () => {
  const browser = await chromium.launch({ args: [`--host-resolver-rules=MAP ai.holy-grail.ch ${IP}, MAP sso.holy-grail.ch ${IP}`] });
  const st = `${OUT}/state.json`;
  await login(browser, st);
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1, storageState: st });
  const tok = (await ctx.cookies("https://ai.holy-grail.ch")).find((c) => c.name === "token")?.value;
  const api = { headers: { Authorization: `Bearer ${tok}`, "Content-Type": "application/json" } };
  const page = await ctx.newPage();
  let chatId = null;
  try {
    await page.goto("https://ai.holy-grail.ch/", { waitUntil: "domcontentloaded" });
    await page.waitForSelector("#ai-status-pill", { timeout: 20000 });
    const input = page.locator("#chat-input").first();
    await input.waitFor({ timeout: 20000 });
    await input.click();
    await page.keyboard.type("Fair queue test from the canary: reply with the single word ok.");
    await page.keyboard.press("Enter");
    const t0 = Date.now();
    await page.waitForURL(/\/c\//, { timeout: 30000 }).catch(() => {});
    chatId = (page.url().match(/\/c\/([^/?#]+)/) || [])[1] || null;
    let seen = null;
    for (let i = 0; i < 40 && !seen; i++) {
      const txt = await page.locator("#ai-status-pill").innerText().catch(() => "");
      if (/you're #\d+/.test(txt)) seen = txt;
      else await page.waitForTimeout(1000);
    }
    check(!!seen, `pill shows the own place: "${seen || "never"}"`);
    if (seen) await page.screenshot({ path: `${OUT}/1-pill-own-place.png` });
    const raw = await page.evaluate(async () => (await fetch("/ai-status", { cache: "no-store" })).text());
    const j = JSON.parse(raw);
    const bad = keys(j).filter((k) => !ALLOWED.has(k));
    check(bad.length === 0, `status JSON only allow-listed keys${bad.length ? ": " + bad : ""}`);
    check(!/@|canary|example|holy-grail/i.test(raw), "status JSON has no mail, name or host");
    check(j.mine && Object.keys(j.mine).sort().join() === "position,running,wait_s", `mine = own numbers only: ${JSON.stringify(j.mine)}`);
    await page.locator("#ai-status-pill").click();
    await page.waitForTimeout(800);
    const ptxt = await page.locator("#ai-status-panel").innerText();
    check(/Your requests\s+(#\d+ in line|\d+ running)/.test(ptxt), `panel "Your requests": ${(ptxt.match(/Your requests[^\n]*\n?[^\n]*/) || [""])[0].replace(/\n/g, " ")}`);
    await page.screenshot({ path: `${OUT}/2-panel-your-requests.png` });
    await page.mouse.click(200, 700);
    // the answer arrives once the queue lets it through
    const done = await page.waitForFunction(() => [...document.querySelectorAll("#response-content-container, .chat-assistant")].some((e) => /\bok\b/i.test(e.innerText)), null, { timeout: 300000 }).then(() => true).catch(() => false);
    check(done, `answer arrived after ${Math.round((Date.now() - t0) / 1000)} s`);
    await page.waitForTimeout(6000);
    const after = await page.locator("#ai-status-pill").innerText();
    check(!/you're #/.test(after), `pill back to the shared state after the answer: "${after}"`);
    await page.screenshot({ path: `${OUT}/3-answered.png` });
  } finally {
    if (chatId) {
      const r = await ctx.request.delete(`https://ai.holy-grail.ch/api/v1/chats/${chatId}`, api);
      console.log(`test chat deleted: http ${r.status()}`);
    } else console.log("no chat id seen: check the canary's chat list by hand");
    await browser.close();
  }
  console.log(fails ? `FAILED ${fails}` : "all ok");
  process.exit(fails ? 1 : 0);
})();
