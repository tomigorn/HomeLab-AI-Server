// Real chats with the assistant in a browser with a throwaway account (run.sh browser): uploads go through the message box, pictures are saved to <out>.
// node browser.cjs <cases.json> <out dir>    cases: [{name, steps: [{text, files?: [path]}]}]; files may name pictures of earlier cases as "@<case>-<step>"
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require("/home/pi/development/private/claude-config/tools/browser/node_modules/playwright");
const HOST = "http://127.0.0.1:13000";
const [cases, OUT] = [JSON.parse(fs.readFileSync(process.argv[2], "utf8")), process.argv[3]];
const MODEL = process.env.MODEL || "assistant";
fs.mkdirSync(OUT, { recursive: true });

(async () => {
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, deviceScaleFactor: 1 });
  await ctx.addCookies([{ name: "token", value: process.env.TOKEN, url: HOST }]);
  await ctx.addInitScript((t) => localStorage.setItem("token", t), process.env.TOKEN);
  const page = await ctx.newPage();
  const api = (method, url, body) => page.evaluate(async ([m, u, b]) => {
    const r = await fetch(u, { method: m, headers: { Authorization: `Bearer ${localStorage.token}`, "Content-Type": "application/json" }, body: b ? JSON.stringify(b) : undefined });
    return r.ok ? r.json() : { error: r.status };
  }, [method, url, body]);
  const chats = [];
  for (const c of cases) {
    let old = null;
    if (c.old) {
      // a chat from before the change, begun with an entry that is hidden now
      const [u, a] = [crypto.randomUUID(), crypto.randomUUID()];
      const m = { [u]: { id: u, parentId: null, childrenIds: [a], role: "user", content: "My favourite colour is teal.", timestamp: 1, models: [c.old] }, [a]: { id: a, parentId: u, childrenIds: [], role: "assistant", content: "Noted: teal.", model: c.old, timestamp: 2, done: true } };
      await page.goto(HOST, { waitUntil: "domcontentloaded" });
      old = (await api("POST", "/api/v1/chats/new", { chat: { title: "old chat", models: [c.old], history: { currentId: a, messages: m }, messages: Object.values(m) } })).id;
      chats.push(old);
    }
    const before = old ? 2 : 0;
    await page.goto(old ? `${HOST}/c/${old}` : c.fresh ? HOST : `${HOST}/?models=${MODEL}`, { waitUntil: "domcontentloaded" });
    await page.locator("#chat-input").first().waitFor({ timeout: 40000 });
    await page.waitForTimeout(2500);
    let known = 0;
    for (const [i, step] of c.steps.entries()) {
      const tag = `${c.name}-${i + 1}`;
      try {
        if (step.files) {
          await page.locator('input[type="file"]').first().setInputFiles(step.files.map((f) => (f.startsWith("@") ? path.join(OUT, `${f.slice(1)}.png`) : f)));
          await page.waitForTimeout(4000);
        }
        const box = page.locator("#chat-input").first();
        await box.click();
        await page.keyboard.insertText(step.text);
        if (i === 0) await page.screenshot({ path: `${OUT}/${tag}-before.png` });
        await page.keyboard.press("Enter");
        const t = Date.now();
        await page.waitForURL(/\/c\//, { timeout: 60000 });
        const id = page.url().split("/c/")[1].split(/[?#]/)[0];
        if (!chats.includes(id)) chats.push(id);
        let last = null;
        for (;;) {
          await page.waitForTimeout(3000);
          const chat = await api("GET", `/api/v1/chats/${id}`).catch(() => ({}));
          const h = chat.chat?.history;
          last = h?.messages?.[h.currentId];
          const count = Object.keys(h?.messages || {}).length;
          if (last?.role === "assistant" && last.done && count >= before + (i + 1) * 2) break;
          if (Date.now() - t > 1200000) throw new Error("no answer after 20 min");
        }
        const pictures = (last.files || []).filter((f) => f.type === "image" || (f.content_type || "").startsWith("image/"));
        const status = (last.statusHistory || []).map((s) => s.description).filter(Boolean);
        const url = pictures.length ? pictures[pictures.length - 1].url : null;
        if (url) {
          const data = await page.evaluate(async (u) => {
            const r = await fetch(u.startsWith("/") ? u : `/api/v1/files/${u}/content`, { headers: { Authorization: `Bearer ${localStorage.token}` } });
            const b = new Uint8Array(await r.arrayBuffer());
            let s = "";
            for (let k = 0; k < b.length; k += 32768) s += String.fromCharCode(...b.subarray(k, k + 32768));
            return btoa(s);
          }, url);
          fs.writeFileSync(`${OUT}/${tag}.png`, Buffer.from(data, "base64"));
        }
        await page.waitForTimeout(2500);
        await page.screenshot({ path: `${OUT}/${tag}-chat.png` });
        console.log(JSON.stringify({ case: tag, seconds: Math.round((Date.now() - t) / 1000), pictures: pictures.length, error: last.error || null, model: last.model, status, said: (last.content || "").replace(/<details[\s\S]*?<\/details>/g, "").trim().slice(0, 9000), sources: (last.sources || []).map((s) => s.source?.url || s.source?.name).slice(0, 5) }));
      } catch (e) {
        await page.screenshot({ path: `${OUT}/${tag}-error.png` }).catch(() => {});
        console.log(JSON.stringify({ case: tag, FAILED: String(e).slice(0, 200) }));
        break;
      }
    }
  }
  for (const id of chats) await api("DELETE", `/api/v1/chats/${id}`);
  console.log(`deleted ${chats.length} test chats`);
  await browser.close();
})();
