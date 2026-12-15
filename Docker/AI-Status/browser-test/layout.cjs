// Usage pill layout test as the canary: desktop + Pixel 7 + iPhone 14, new chat (with the uncensored warning banner) and an own chat (created through the API, no llama request), panel closed/open; the pill must not intersect the banner or any text/control in the top 200 px; panel hints with a mocked /ai-status.
const { chromium, devices, login, IP } = require("./lib.cjs");
const fs = require("node:fs");
const OUT = process.argv[2] || "/home/pi/.cache/claude-work/ai-pill/shots";
const LOADER = process.env.LOCAL_LOADER ? fs.readFileSync("/home/pi/HomeLab-AI-Server/Docker/Open-WebUI/loader.js", "utf8") : null;
fs.mkdirSync(OUT, { recursive: true });
const profiles = [
  ["desktop", { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }],
  ["pixel7", { ...devices["Pixel 7"], deviceScaleFactor: 1 }],
  ["iphone14", { ...devices["iPhone 14"], deviceScaleFactor: 1 }],
];
const inter = (a, b) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
let fails = 0;
const check = (ok, msg) => { console.log(`${ok ? "PASS" : "FAIL"} ${msg}`); if (!ok) fails++; };

(async () => {
  const browser = await chromium.launch({ args: [`--host-resolver-rules=MAP ai.holy-grail.ch ${IP}, MAP sso.holy-grail.ch ${IP}`] });
  const st = process.env.STATE || "/home/pi/.cache/claude-work/ai-pill/state.json";
  await login(browser, st);
  let chatId = null, api = null;
  try {
    for (const [name, opts] of profiles) {
      const ctx = await browser.newContext({ ...opts, storageState: st });
      if (LOADER) await ctx.route("**/static/loader.js", (r) => r.fulfill({ contentType: "application/javascript", headers: { "cache-control": "no-store" }, body: LOADER }));
      if (!chatId) {
        const t = await ctx.cookies("https://ai.holy-grail.ch");
        const tok = t.find((c) => c.name === "token")?.value;
        api = { headers: { Authorization: `Bearer ${tok}`, "Content-Type": "application/json" } };
        const id1 = crypto.randomUUID(), id2 = crypto.randomUUID(), ts = Math.floor(Date.now() / 1000);
        const r = await ctx.request.post("https://ai.holy-grail.ch/api/v1/chats/new", { ...api, data: { chat: {
          title: "Layout test chat with a rather long title to check the header", models: [], params: {}, timestamp: Date.now(),
          history: { currentId: id2, messages: {
            [id1]: { id: id1, parentId: null, childrenIds: [id2], role: "user", content: "Layout test message from the canary.", timestamp: ts },
            [id2]: { id: id2, parentId: id1, childrenIds: [], role: "assistant", content: "Layout test answer. ".repeat(40), timestamp: ts, done: true },
          } },
          messages: [],
        } } });
        const j = await r.json(); chatId = j.id; console.log("chat created", r.status(), !!chatId);
      }
      const page = await ctx.newPage();
      for (const [pageName, url] of [["new", "https://ai.holy-grail.ch/"], ["chat", `https://ai.holy-grail.ch/c/${chatId}`]]) {
        await page.goto(url, { waitUntil: "domcontentloaded" });
        await page.waitForSelector("#ai-status-pill", { timeout: 20000 });
        await page.waitForFunction(() => document.querySelector("#ai-status-pill").dataset.state && document.querySelector("#ai-status-pill").dataset.state !== "unavailable", null, { timeout: 15000 }).catch(() => {});
        await page.waitForTimeout(2500);
        const tag = `${name}/${pageName}`;
        const vp = page.viewportSize();
        // header items: every visible button/link/leaf text in the top band except the pill and panel
        const hdr = await page.evaluate(() => {
          const out = [];
          for (const e of document.querySelectorAll("button, a, h1, h2, [role=button], div, span")) {
            if (e.closest("#ai-status-pill, #ai-status-panel, #ai-status-backdrop")) continue;
            const isLeafText = e.children.length === 0 && e.textContent.trim().length > 0;
            const clickable = ["BUTTON", "A"].includes(e.tagName) || e.getAttribute("role") === "button";
            if (!isLeafText && !clickable) continue;
            const r = e.getBoundingClientRect();
            if (r.width < 4 || r.height < 4 || r.top > 60 || r.bottom < 0) continue;
            const cs = getComputedStyle(e);
            if (cs.visibility === "hidden" || cs.display === "none" || +cs.opacity === 0) continue;
            out.push({ tag: e.tagName, text: e.textContent.trim().slice(0, 40), r: r.toJSON() });
          }
          return out;
        });
        const pr = await page.locator("#ai-status-pill").boundingBox();
        const pillR = { left: pr.x, right: pr.x + pr.width, top: pr.y, bottom: pr.y + pr.height };
        const hits = hdr.filter((h) => inter(pillR, h.r));
        check(hits.length === 0, `${tag}: pill ${Math.round(pr.x)},${Math.round(pr.y)} ${Math.round(pr.width)}x${Math.round(pr.height)} vs ${hdr.length} header items` + (hits.length ? " overlaps: " + hits.map((h) => `${h.tag}"${h.text}"`).join(", ") : ""));
        check(pr.x >= 0 && pr.x + pr.width <= vp.width, `${tag}: pill inside viewport`);
        // every visible text line (Range rects, so a wrapped paragraph is not one big box) and control in the top 200 px
        const top = await page.evaluate(() => {
          const out = [];
          const skip = (e) => !e || e.closest("#ai-status-pill, #ai-status-panel, #ai-status-backdrop");
          const shown = (e) => { for (let x = e; x && x !== document.body; x = x.parentElement) { const c = getComputedStyle(x); if (c.visibility === "hidden" || c.display === "none" || +c.opacity === 0) return false; } return true; };
          const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
          for (let n = w.nextNode(); n; n = w.nextNode()) {
            if (!n.textContent.trim() || skip(n.parentElement) || !shown(n.parentElement)) continue;
            const rg = document.createRange(); rg.selectNodeContents(n);
            const nav = document.querySelector("nav")?.getBoundingClientRect();
            for (const rr of rg.getClientRects()) {
              // clip to overflow:hidden ancestors (a truncated title is only visible as far as its box)
              let r = rr.toJSON();
              for (let x = n.parentElement; x && x !== document.body; x = x.parentElement) {
                const c = getComputedStyle(x);
                if (["hidden", "clip"].includes(c.overflowX)) { const b = x.getBoundingClientRect(); r = { left: Math.max(r.left, b.left), right: Math.min(r.right, b.right), top: r.top, bottom: r.bottom }; }
              }
              if (r.right - r.left < 2 || r.bottom - r.top < 2 || r.top >= 200 || r.bottom <= 0) continue;
              // chat text scrolled under the sticky header bar is covered by it by design
              if (nav && !n.parentElement.closest("nav") && (r.top + r.bottom) / 2 < nav.bottom) continue;
              out.push({ kind: "text", text: n.textContent.trim().slice(0, 30), r });
            }
          }
          for (const e of document.querySelectorAll("button, a, input, textarea, [role=button], img, svg")) {
            if (skip(e) || !shown(e)) continue;
            const r = e.getBoundingClientRect();
            if (r.width >= 2 && r.height >= 2 && r.top < 200 && r.bottom > 0) out.push({ kind: e.tagName.toLowerCase(), text: (e.getAttribute("aria-label") || e.id || e.textContent || "").trim().slice(0, 30), r: r.toJSON() });
          }
          return out;
        });
        const hit2 = top.filter((h) => inter(pillR, h.r));
        check(hit2.length === 0, `${tag}: pill clear of ${top.length} text lines/controls in the top 200 px` + (hit2.length ? " overlaps: " + hit2.map((h) => `${h.kind}"${h.text}"`).join(", ") : ""));
        if (pageName === "new") {
          const banner = top.filter((h) => h.kind === "text" && /Warning|UNCENSORED|deleted/i.test(h.text));
          check(banner.length >= 2, `${tag}: warning banner is on the page (${banner.length} text lines found in the top 200 px)`);
        }
        const title = await page.evaluate(() => document.title);
        await page.screenshot({ path: `${OUT}/${name}-${pageName}-closed.png` });
        await page.locator("#ai-status-pill").click();
        await page.waitForTimeout(600);
        const panel = page.locator("#ai-status-panel");
        check(await panel.isVisible(), `${tag}: panel opens`);
        const pb = await panel.boundingBox();
        check(pb.x >= 0 && pb.x + pb.width <= vp.width + 0.5 && pb.y >= 0 && pb.y + pb.height <= vp.height + 0.5, `${tag}: panel inside viewport (${Math.round(pb.width)}x${Math.round(pb.height)})`);
        const cs = await page.evaluate(() => { const c = getComputedStyle(document.querySelector("#ai-status-panel")); const p = getComputedStyle(document.querySelector("#ai-status-pill")); return { bg: c.backgroundColor, outline: p.outlineStyle + " " + p.outlineWidth, text: document.querySelector("#ai-status-panel").innerText }; });
        check(!/rgba\(.*,\s*0(\.\d+)?\)$/.test(cs.bg) && !cs.bg.includes("transparent"), `${tag}: panel background solid (${cs.bg})`);
        check(cs.outline.startsWith("none") || cs.outline.endsWith(" 0px"), `${tag}: no focus ring after click (${cs.outline})`);
        check(/CPU \d+ cores/.test(cs.text) && cs.text.includes("AI uses one thread per physical core"), `${tag}: CPU relative to cores + hint`);
        check(/programs [\d.]+ GB/.test(cs.text) && /model data [\d.]+ GB/.test(cs.text) && /free [\d.]+ GB/.test(cs.text) && cs.text.includes("model data = AI models kept in RAM for speed"), `${tag}: RAM legend + hint`);
        const seg = await page.evaluate(() => [...document.querySelectorAll("#ai-status-panel .stack>i")].map((i) => Math.round(i.getBoundingClientRect().width)));
        check(seg.length === 2 && seg[1] > seg[0], `${tag}: stacked bar segments ${seg}`);
        if (name !== "desktop") {
          check(Math.abs(pb.width - vp.width) < 1, `${tag}: panel full width`);
          check(await page.locator("#ai-status-panel .close").isVisible(), `${tag}: close control visible`);
        }
        await page.screenshot({ path: `${OUT}/${name}-${pageName}-open.png` });
        if (name !== "desktop") {
          await page.locator("#ai-status-panel .close").click();
          check(!(await panel.isVisible()), `${tag}: close button closes`);
          await page.locator("#ai-status-pill").click(); await page.waitForTimeout(300);
          await page.mouse.click(vp.width / 2, 40);
          await page.waitForTimeout(300);
          check(!(await panel.isVisible()), `${tag}: tap outside closes`);
        } else {
          await page.mouse.click(200, 600); await page.waitForTimeout(300);
          check(!(await panel.isVisible()), `${tag}: click outside closes`);
        }
        const kb = await page.evaluate(() => { document.activeElement.blur?.(); return 0; });
      }
      await ctx.close();
    }
    // panel hints with a mocked /ai-status
    const mock = (gpuLoad, vram) => ({ state: "free", running: 0, waiting: 0, wait_s: 0, model: "main", model_id: "qwen4-35b-a3b", work: null, benchmark_series: false, gpu: { load_pct: gpuLoad, vram_used_gib: vram, vram_total_gib: 11.7 }, cpu_pct: 98, cpu_cores: 20, ram: { programs_gib: 5, cache_gib: 230, free_gib: 12, total_gib: 247 }, speed: { read_tok_s: 800, write_tok_s: 30 }, updated: 1 });
    for (const [label, gpuLoad, vram, want] of [["GPU memory full, load low", 27, 11.0, true], ["GPU load high", 80, 11.0, false], ["GPU memory not full", 27, 6.0, false]]) {
      const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, storageState: st });
      await ctx.route("**/ai-status", (r) => r.fulfill({ contentType: "application/json", body: JSON.stringify(mock(gpuLoad, vram)) }));
      if (LOADER) await ctx.route("**/static/loader.js", (r) => r.fulfill({ contentType: "application/javascript", headers: { "cache-control": "no-store" }, body: LOADER }));
      const page = await ctx.newPage();
      await page.goto("https://ai.holy-grail.ch/", { waitUntil: "domcontentloaded" });
      await page.waitForSelector("#ai-status-pill", { timeout: 20000 });
      await page.waitForTimeout(1500);
      await page.locator("#ai-status-pill").click();
      const txt = await page.locator("#ai-status-panel").innerText();
      check(txt.includes("low because the GPU waits for model parts in RAM") === want, `mock ${label}: GPU hint ${want ? "shown" : "absent"}`);
      check(txt.includes("CPU 20 cores") && txt.includes("98 %") && txt.includes("AI uses one thread per physical core"), `mock ${label}: "CPU 20 cores: 98 %" + thread hint`);
      if (want) await page.screenshot({ path: `${OUT}/desktop-mock-hints.png` });
      await ctx.close();
    }
  } finally {
    if (chatId) {
      const ctx = await browser.newContext({ storageState: st });
      const t = (await ctx.cookies("https://ai.holy-grail.ch")).find((c) => c.name === "token")?.value;
      const r = await ctx.request.delete(`https://ai.holy-grail.ch/api/v1/chats/${chatId}`, { headers: { Authorization: `Bearer ${t}` } });
      console.log("chat deleted", r.status());
    }
    await browser.close();
  }
  console.log(fails ? `RESULT FAIL (${fails})` : "RESULT PASS");
  process.exitCode = fails ? 1 : 0;
})();
