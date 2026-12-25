// One real chat with the served page: upload, paint, watch the card, tap an older version, paint again. LIVE=1 run.sh <picture dir> <out dir>
const path = require("node:path");
const fs = require("node:fs");
const { chromium } = require("/home/pi/development/private/claude-config/tools/browser/node_modules/playwright");
const HOST = "http://127.0.0.1:13000";
const [IN, OUT] = process.argv.slice(2);
fs.mkdirSync(OUT, { recursive: true });

(async () => {
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  await ctx.addCookies([{ name: "token", value: process.env.TOKEN, url: HOST }]);
  await ctx.addInitScript((t) => localStorage.setItem("token", t), process.env.TOKEN);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => console.log("SCRIPT ERROR", String(e).slice(0, 200)));
  const answer = async (name) => {
    const t = Date.now(), said = [];
    let shot = false;
    for (;;) {
      await page.waitForTimeout(3000);
      const now = await page.evaluate(() => { const c = document.querySelector("[data-ux-card]"); return c ? `${c.innerText.replace(/\s+/g, " ")} | ${c.querySelector("[role=progressbar]").getAttribute("aria-valuenow")} %` : ""; });
      if (now && now !== said[said.length - 1]) said.push(now);
      if (now && !shot) { shot = true; await page.screenshot({ path: `${OUT}/${name}-painting.png` }); }
      const n = await page.locator("[data-ux-strip] button, [data-ux-save]").count();
      const id = page.url().split("/c/")[1];
      const done = await page.evaluate(async (i) => { const h = (await (await fetch(`/api/v1/chats/${i}`, { headers: { Authorization: `Bearer ${localStorage.token}` } })).json()).chat?.history; const m = h?.messages?.[h.currentId]; return m?.role === "assistant" && m.done; }, id).catch(() => false);
      if (done && n) break;
      if (Date.now() - t > 1200000) { console.log("no answer after 20 min"); break; }
    }
    await page.waitForTimeout(3000);
    await page.screenshot({ path: `${OUT}/${name}-done.png` });
    console.log(name, Math.round((Date.now() - t) / 1000), "s; card:", said.filter((_, i) => i % Math.ceil(said.length / 8) === 0 || i === said.length - 1).join(" / "));
    console.log("  strip:", await page.locator("[data-ux-strip] button").allInnerTexts());
  };
  const send = async (text) => { await page.locator("#chat-input").first().click(); await page.keyboard.press("End"); await page.keyboard.insertText(text); await page.keyboard.press("Enter"); };
  await page.goto(`${HOST}/?models=assistant`, { waitUntil: "domcontentloaded" });
  await page.locator("#chat-input").first().waitFor({ timeout: 40000 });
  await page.waitForTimeout(2500);
  await page.locator('input[type="file"]').first().setInputFiles(path.join(IN, "original.jpg"));
  await page.waitForTimeout(4000);
  await send("Give her a red knitted hat");
  await page.waitForURL(/\/c\//, { timeout: 60000 });
  await answer("first");
  await send("make the wall light blue");
  await answer("second");
  await page.locator("[data-ux-strip] button").nth(0).click();
  await send("a straw hat instead");
  await answer("from-original");
  const id = page.url().split("/c/")[1];
  await page.evaluate((i) => fetch(`/api/v1/chats/${i}`, { method: "DELETE", headers: { Authorization: `Bearer ${localStorage.token}` } }), id);
  await browser.close();
})();
