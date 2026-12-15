const { chromium, devices } = require("/home/pi/development/private/claude-config/tools/browser/node_modules/playwright");
const { createHmac } = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const IP = process.env.HOME_IP;
if (!IP) throw new Error("HOME_IP not set: the home public IP (README, layout check)");
const STATE = path.join(process.env.HOME, ".local/state/canary-totp-counter");
const env = {};
for (const l of fs.readFileSync("/home/pi/Projects/Docker/Authentik/secrets/canary.env", "utf8").split("\n")) { const i = l.indexOf("="); if (i > 0) env[l.slice(0, i)] = l.slice(i + 1).trim(); }
function totp(b32, counter) {
  const a = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"; let bits = "";
  for (const c of b32.replace(/=+$/, "").toUpperCase()) bits += a.indexOf(c).toString(2).padStart(5, "0");
  const key = Buffer.from(bits.match(/.{8}/g).map((b) => parseInt(b, 2)));
  const buf = Buffer.alloc(8); buf.writeBigUInt64BE(BigInt(counter));
  const mac = createHmac("sha1", key).update(buf).digest(); const off = mac[mac.length - 1] & 0x0f;
  return String((mac.readUInt32BE(off) & 0x7fffffff) % 1000000).padStart(6, "0");
}
let last = -1; try { last = Number(fs.readFileSync(STATE, "utf8")); } catch {}
async function code(page) {
  let c = Math.floor(Date.now() / 30000);
  if (c <= last) { await page.waitForTimeout((last + 1) * 30000 - Date.now() + 500); c = last + 1; }
  last = c; fs.writeFileSync(STATE, String(c)); return totp(env.CANARY_TOTP_B32, c);
}
const vis = async (p, s) => { const e = p.locator(s).first(); return (await e.count()) > 0 && (await e.isVisible()); };
async function login(browser, stateFile) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const page = await ctx.newPage(); let codes = 0;
  await page.goto("https://ai.holy-grail.ch/", { waitUntil: "networkidle", timeout: 45000 });
  for (let i = 0; i < 25; i++) {
    await page.waitForLoadState("networkidle").catch(() => {});
    const u = new URL(page.url());
    if (u.host === "ai.holy-grail.ch") {
      if (u.pathname.startsWith("/auth")) { const b = page.locator('button:has-text("Holy Grail")').first(); if (await b.count()) { await b.click(); await page.waitForTimeout(2000); continue; } }
      else if (await page.locator("#chat-input, textarea, [contenteditable=true]").first().isVisible().catch(() => false)) break;
      await page.waitForTimeout(1500); continue;
    }
    if (await vis(page, 'input[name="uidField"]')) { await page.fill('input[name="uidField"]', env.CANARY_USERNAME); if (await vis(page, 'input[name="password"]')) await page.fill('input[name="password"]', env.CANARY_PASSWORD); await page.locator('button[type="submit"]').first().click(); }
    else if (await vis(page, 'input[name="password"]')) { await page.fill('input[name="password"]', env.CANARY_PASSWORD); await page.locator('button[type="submit"]').first().click(); }
    else if (await vis(page, 'input[name="code"]')) { if (++codes > 2) throw new Error("code asked >2 times"); await page.fill('input[name="code"]', await code(page)); await page.locator('button[type="submit"]').first().click(); }
    else if (await vis(page, 'button:text-is("No")')) await page.locator('button:text-is("No")').first().click();
    else await page.waitForTimeout(1000);
    await page.waitForTimeout(1500);
  }
  if (new URL(page.url()).host !== "ai.holy-grail.ch") throw new Error("login failed at " + page.url());
  await ctx.storageState({ path: stateFile }); await ctx.close();
}
module.exports = { chromium, devices, login, IP };
