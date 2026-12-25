// What the chat page has to do with pictures (docs/specs/chat-ux.md, "The page").
module.exports = async ({ page, open, show, ids, check, devices, OUT, HOST }) => {
  const newest = (p) => p.locator('div[data-ux]:not([data-ux-old])').last();
  const seen = (l) => l.first().isVisible().catch(() => false);

  const looks = async (p, name) => {
    await show(p, ids.done, `${name}-done`);
    const view = p.viewportSize();
    const box = await p.locator(".chat-assistant button:not([data-ux-thumb]) > img").last().boundingBox();
    const input = await p.locator("#message-input-container").boundingBox();
    check(`${name}: the whole picture is in view`, box && box.height > 200 && box.y >= 38 && box.y + box.height <= input.y, box ? `${Math.round(box.width)}x${Math.round(box.height)} at ${Math.round(box.y)}, box starts ${Math.round(input.y)}` : "no picture");
    const ratio = await p.locator(".chat-assistant button:not([data-ux-thumb]) > img").last().evaluate((i) => (i.clientWidth / i.clientHeight) / (i.naturalWidth / i.naturalHeight));
    check(`${name}: not stretched`, Math.abs(ratio - 1) < 0.03, ratio.toFixed(2));
    const strip = p.locator("[data-ux-strip] button");
    check(`${name}: strip with the original and three versions`, (await strip.count()) === 4, String(await strip.count()));
    const tools = await p.locator("[data-ux-acts]").boundingBox();
    check(`${name}: strip and buttons are in view too`, tools && tools.y + tools.height <= input.y, tools ? `${Math.round(tools.y + tools.height)} of ${Math.round(input.y)}` : "none");
    check(`${name}: one strip only`, (await p.locator("[data-ux-strip]").count()) === 1);
    check(`${name}: the newest is marked`, (await strip.last().getAttribute("aria-current").catch(() => "")) === "true");
    check(`${name}: nothing wider than the screen`, await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    check(`${name}: no tool line, no speed line, no "ready"`, !(await seen(newest(p).getByText("change_picture"))) && !(await seen(newest(p).getByText("tok/s"))) && !(await seen(newest(p).getByText("Picture ready"))));
    return view;
  };

  await looks(page, "computer");
  const help = async (p, name, label) => {
    const l = p.locator("#sidebar [data-ux-help] a");
    check(`${name}: one help entry in the menu`, (await l.count()) === 1 && (await seen(l)) && (await l.innerText()).trim() === label, await l.innerText().catch(() => "none"));
    check(`${name}: it opens the guide in a new tab`, (await l.getAttribute("href").catch(() => "")) === "https://wiki.holy-grail.ch/ai/guide/" && (await l.getAttribute("target")) === "_blank" && /noopener/.test(await l.getAttribute("rel")));
    await p.screenshot({ path: `${OUT}/${name}-menu.png` });
  };
  await help(page, "computer", "Help");
  await page.locator("#model-selector-model-button, [id^=model-selector]").first().click();
  await page.waitForTimeout(800);
  await page.screenshot({ path: `${OUT}/computer-names.png` });
  await page.keyboard.press("Escape");
  const top = () => page.locator("#messages-container").evaluate((b) => b.scrollTop);
  await page.mouse.move(640, 400);
  await page.mouse.wheel(0, -700);
  await page.waitForTimeout(900);
  const [a, b] = [await top(), await page.waitForTimeout(1500).then(top)];
  check("scrolling up is left alone", a === b && !(await page.locator("#messages-container").evaluate((x) => x.scrollHeight - x.scrollTop - x.clientHeight < 40)), `${a} ${b}`);
  await newest(page).locator("[data-ux-info]").click();
  check("details: speed line shows after ⓘ", await seen(newest(page).getByText("tok/s")));
  await page.screenshot({ path: `${OUT}/computer-details.png` });

  const text = () => page.locator("#chat-input").innerText().then((t) => t.trim());
  await page.locator("[data-ux-strip] button").nth(1).click();
  check("version 1 is two back", /2 versions back/.test(await text()), await text());
  await page.keyboard.type("with a red hat");
  await page.locator("[data-ux-strip] button").nth(0).click();
  check("another tap changes only the start", /^Take the original.*with a red hat$/.test(await text()), await text());
  await page.screenshot({ path: `${OUT}/computer-from-original.png` });

  const wait = page.waitForEvent("download", { timeout: 8000 }).catch(() => null);
  await page.locator("[data-ux-save]").click();
  const file = await wait;
  check("save gives a file", file !== null && /\.(png|jpg)$/.test(file.suggestedFilename()), file ? file.suggestedFilename() : "nothing");

  await page.locator(".chat-assistant button:not([data-ux-thumb]) > img").last().click();
  await page.waitForTimeout(800);
  await page.screenshot({ path: `${OUT}/computer-large.png` });
  check("a tap on the picture enlarges it", await page.evaluate(() => [...document.querySelectorAll("img")].some((i) => i.clientHeight > innerHeight * 0.75)));
  await page.keyboard.press("Escape");

  const painting = async (p, name, id, words) => {
    await show(p, id, `${name}-paint`);
    const card = p.locator("[data-ux-card]");
    check(`${name}: progress card`, (await card.count()) === 1 && (await card.getByRole("progressbar").count()) === 1);
    const t = (await card.innerText().catch(() => "")).replace(/\s+/g, " ");
    check(`${name}: card says step and time`, words.every((w) => t.includes(w)), t);
    check(`${name}: the plain line is gone`, !(await seen(newest(p).locator(".status-description"))));
  };
  await painting(page, "computer", ids.paint, ["step 2 of 2", "ready around"]);

  const told = [];
  const listen = (r) => { if (new URL(r.url()).host !== new URL(HOST).host && !r.url().startsWith("blob:") && !r.url().startsWith("data:")) told.push([r.url(), r.headers().authorization ? "WITH LOGIN" : "no login"].join(" ")); };
  page.on("request", listen);
  await show(page, ids.foreign, "computer-foreign");
  page.off("request", listen);
  check("the login never goes to a foreign server", !told.some((t) => t.endsWith("WITH LOGIN")), told.join(", "));
  check("a foreign picture is not in the strip", (await page.locator("[data-ux-strip] button").count()) <= 1);

  let asked = 0;
  const count = (r) => { if (r.url().includes(`/api/v1/chats/${ids.text}`)) asked += 1; };
  page.on("request", count);
  await show(page, ids.text, "computer-text");
  await page.waitForTimeout(3000);
  page.off("request", count);
  check("no repeated questions to the server", asked <= 4, `${asked} requests`);
  check("text chat: no strip, no card", (await page.locator("[data-ux-strip], [data-ux-card]").count()) === 0);
  check("text chat: answer there, speed behind ⓘ", (await seen(newest(page).getByText("only one thread"))) && !(await seen(newest(page).getByText("tok/s"))));

  const phone = await open({ ...devices["iPhone 13"], defaultBrowserType: undefined, colorScheme: "dark" });
  await phone.addInitScript(() => { localStorage.setItem("theme", "dark"); localStorage.setItem("locale", "de-DE"); });
  await looks(phone, "phone");
  await phone.locator("#sidebar-toggle-button").first().click();
  await phone.waitForTimeout(900);
  await help(phone, "phone", "Hilfe");
  await phone.mouse.click(370, 400);
  await phone.waitForTimeout(900);
  await phone.locator("[data-ux-strip] button").nth(2).click();
  const german = (await phone.locator("#chat-input").innerText()).trim();
  check("phone: German words", /1 Version zurück/.test(german), german);
  await painting(phone, "phone", ids.german, ["Schritt 2 von 2", "fertig etwa um"]);
};
