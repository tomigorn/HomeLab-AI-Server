// The chat page with ready-made pictures, nothing is painted: a throwaway account gets a chat whose messages are written through the API. This repo's loader.js and custom.css are used in the browser instead of the served ones, so changes can be looked at before anybody gets them.
// run.sh <picture dir> <out dir> [dom]     picture dir: original.jpg v1.jpg v2.jpg v3.jpg; dom = also print the structure of the newest answer
const fs = require("node:fs");
const path = require("node:path");
const { chromium, devices } = require("/home/pi/development/private/claude-config/tools/browser/node_modules/playwright");
const HOST = "http://127.0.0.1:13000";
const [IN, OUT, DOM] = process.argv.slice(2);
const HERE = path.resolve(__dirname, "../../../Docker/Open-WebUI");
fs.mkdirSync(OUT, { recursive: true });
const checks = [];
const check = (name, ok, more = "") => { checks.push(ok); console.log(`${ok ? "ok  " : "FAIL"} ${name}${more ? `  (${more})` : ""}`); };

(async () => {
  const browser = await chromium.launch();
  const open = async (options) => {
    const ctx = await browser.newContext(options);
    await ctx.addCookies([{ name: "token", value: process.env.TOKEN, url: HOST }]);
    await ctx.addInitScript((t) => { localStorage.setItem("token", t); localStorage.setItem("sidebar", "true"); }, process.env.TOKEN);
    for (const [name, type] of [["loader.js", "text/javascript"], ["custom.css", "text/css"]]) await ctx.route(`**/static/${name}*`, (r) => r.fulfill({ contentType: type, body: fs.readFileSync(path.join(HERE, name), "utf8") }));
    const page = await ctx.newPage();
    page.on("pageerror", (e) => check("no script error", false, String(e).slice(0, 160)));
    return page;
  };
  const page = await open({ viewport: { width: 1280, height: 900 } });
  await page.goto(HOST, { waitUntil: "domcontentloaded" });
  const api = (method, url, body) => page.evaluate(async ([m, u, b]) => {
    const r = await fetch(u, { method: m, headers: { Authorization: `Bearer ${localStorage.token}`, "Content-Type": "application/json" }, body: b ? JSON.stringify(b) : undefined });
    return r.ok ? r.json() : { error: r.status };
  }, [method, url, body]);
  const upload = async (name) => {
    const id = await page.evaluate(async ([n, b64]) => {
      const f = new FormData();
      f.append("file", new Blob([Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))], { type: "image/jpeg" }), n);
      return (await (await fetch("/api/v1/files/?process=false", { method: "POST", headers: { Authorization: `Bearer ${localStorage.token}` }, body: f })).json()).id;
    }, [name, fs.readFileSync(path.join(IN, name)).toString("base64")]);
    return id;
  };
  const files = {};
  for (const n of ["original", "v1", "v2", "v3"]) files[n] = await upload(`${n}.jpg`);
  const chat = async (title, turns) => {
    const messages = {};
    let last = null;
    for (const [role, content, more] of turns) {
      const id = crypto.randomUUID();
      messages[id] = { id, parentId: last, childrenIds: [], role, content, timestamp: 1766600000, ...(role === "user" ? { models: ["assistant"] } : { model: "assistant", modelName: "Assistant", done: true }), ...more };
      if (last) messages[last].childrenIds.push(id);
      last = id;
    }
    return (await api("POST", "/api/v1/chats/new", { chat: { title, models: ["assistant"], history: { currentId: last, messages }, messages: Object.values(messages) } })).id;
  };
  // as the page itself stores them: uploads by id, pictures of the tool by address
  const image = (n) => ({ files: [{ type: "image", url: n === "original" ? files[n] : `/api/v1/files/${files[n]}/content` }] });
  const status = (...s) => ({ statusHistory: s.map(([description, done]) => ({ description, done })) });
  const tool = '<details type="tool_calls" done="true" id="t1" name="change_picture" arguments="&quot;{}&quot;" result="&quot;{}&quot;" files="" embeds="">\n<summary>Tool Executed</summary>\n</details>\n';
  const tail = "\n\n---\n*⏱ 279 s · 🎨 Qwen-Image-Edit-2511 241 s · ⚡ 30 tok/s*";
  const at = new Date(Date.now() + 150e3).toLocaleTimeString("de-CH", { hour: "2-digit", minute: "2-digit", timeZone: "Europe/Zurich" });
  const step = [`Working on the picture (step 2 of 2), ready around ${at} (about 2 min)`, false];
  const schritt = [`Ich arbeite am Bild (Schritt 2 von 2), fertig etwa um ${at} (rund 2 Min.)`, false];
  const talk = [
    ["user", "Give her a green coat and a yellow scarf", image("original")],
    ["assistant", `${tool}The coat and the scarf are on.${tail}`, { ...image("v1"), ...status(step, ["Picture ready", true]) }],
    ["user", "add a bear who hugs her"],
    ["assistant", `${tool}The bear is in.${tail}`, { ...image("v2"), ...status(step, ["Picture ready", true]) }],
    ["user", "the bear on the other side please"],
    ["assistant", `${tool}Now on the other side.${tail}`, { ...image("v3"), ...status(step, ["Picture ready", true]) }],
  ];
  const ids = { done: await chat("pictures", talk), paint: await chat("painting", [...talk.slice(0, 3), ["assistant", "", { done: false, ...status(step) }]]), foreign: await chat("foreign", [["user", "x", { files: [{ type: "image", url: "https://foreign.example.com/a.jpg" }, { type: "image", url: "//foreign.example.com/b.jpg" }] }], ["assistant", "Here.", image("v1")]]), german: await chat("malen", [...talk.slice(0, 3), ["assistant", "", { done: false, ...status(schritt) }]]), text: await chat("text", [["user", "What is a mutex?"], ["assistant", `A lock that only one thread can hold.\n\n---\n*⏱ 4 s · ⚡ 33 tok/s*`]]) };
  try {
    const show = async (p, id, name) => {
      await p.goto(`${HOST}/c/${id}`, { waitUntil: "domcontentloaded" });
      await p.locator('div[id^="message-"]:not(#message-input-container)').last().waitFor({ timeout: 40000 });
      await p.waitForTimeout(3500);
      await p.screenshot({ path: `${OUT}/${name}.png` });
    };
    if (DOM) {
      for (const k of ["done", "paint"]) {
        await show(page, ids[k], k);
        console.log(`== ${k}\n` + (await page.evaluate(() => {
          const out = [];
          const walk = (e, d) => {
            if (e.tagName === "svg" || d > 22) return;
            const own = [...e.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent.trim()).join(" ").slice(0, 60);
            out.push(`${" ".repeat(d)}${e.tagName.toLowerCase()}${e.id ? "#" + e.id.slice(0, 26) : ""}.${String(e.className).slice(0, 90)}${e.getAttribute("aria-label") ? ` [${e.getAttribute("aria-label")}]` : ""} ${own}`);
            [...e.children].forEach((c) => walk(c, d + 1));
          };
          walk([...document.querySelectorAll('div[id^="message-"]')].filter((m) => !m.id.startsWith('message-input')).pop()?.parentElement, 0);
          return out.join("\n");
        })));
      }
    } else {
      await require("./checks.cjs")({ page, open, show, ids, files, check, devices, OUT, HOST });
    }
  } finally {
    for (const id of Object.values(ids)) await api("DELETE", `/api/v1/chats/${id}`);
    for (const u of Object.values(files)) await api("DELETE", `/api/v1/files/${u}`);
    await browser.close();
  }
  if (checks.length) console.log(`${checks.filter(Boolean).length} of ${checks.length} ok`);
  process.exitCode = checks.every(Boolean) ? 0 : 1;
})();
