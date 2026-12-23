// The pill shows only when a message would wait: loader.js in an empty page with made-up answers. node Docker/AI-Status/browser-test/pill.cjs
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require("/home/pi/development/private/claude-config/tools/browser/node_modules/playwright");
const base = { state: "free", running: 0, waiting: 0, wait_s: 0, mine: { position: 0, running: 0, wait_s: 0 } };
const CASES = [
  ["free", base, false],
  ["one answer runs, places left", { ...base, state: "busy", running: 1 }, false],
  ["all three places taken", { ...base, state: "busy", running: 3 }, true],
  ["somebody waits", { ...base, state: "busy", running: 1, waiting: 1 }, true],
  ["I am in line", { ...base, state: "busy", running: 2, mine: { position: 1, running: 0, wait_s: 40 } }, true],
  ["picture being made", { ...base, state: "image", running: 1 }, true],
  ["model switch", { ...base, state: "switching" }, true],
  ["AI not answering", { ...base, state: "offline" }, true],
  ["status cannot be read", null, false],
];
(async () => {
  const browser = await chromium.launch();
  let fails = 0;
  for (const [name, answer, want] of CASES) {
    const page = await browser.newPage();
    await page.route("**/*", (r) => {
      const u = new URL(r.request().url());
      if (u.pathname === "/ai-status") return answer ? r.fulfill({ json: answer }) : r.fulfill({ status: 503, body: "" });
      return r.fulfill({ contentType: "text/html", body: "<!doctype html><body></body>" });
    });
    await page.goto("http://chat.test/");
    await page.addScriptTag({ content: fs.readFileSync(path.join(__dirname, "../../Open-WebUI/loader.js"), "utf8") });
    await page.waitForTimeout(400);
    const seen = await page.locator("#ai-status-pill").isVisible();
    if (seen !== want) fails++;
    console.log(`${seen === want ? "ok  " : "FAIL"} ${name}: ${seen ? "shown" : "hidden"}`);
    await page.close();
  }
  await browser.close();
  console.log(fails ? `${fails} failed` : "all passed");
  process.exit(fails ? 1 : 0);
})();
