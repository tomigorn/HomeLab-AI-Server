import test from "node:test";
import assert from "node:assert/strict";
import { Scheduler, Queue, createLog } from "../src/index.js";

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const T = { timeout: 5000 };
const quiet = (p) => { p.catch(() => {}); return p; };

test("priority, then order", T, async () => {
  const s = new Scheduler(), seen = [];
  const j = (n, priority) => s.add(n, async () => { seen.push(n); await wait(5); }, { priority });
  await Promise.all([j("a", 0), j("b", 0), j("c", 5), j("d", 5), j("e", 1)]);
  assert.deepEqual(seen, ["a", "c", "d", "e", "b"]);
});
test("never more than parallel", T, async () => {
  const s = new Scheduler({ parallel: 3 }); let now = 0, top = 0;
  await Promise.all(Array.from({ length: 10 }, (_, i) => s.add(String(i), async () => { top = Math.max(top, ++now); await wait(10); now--; })));
  assert.equal(top, 3);
});
test("results and errors", T, async () => {
  const s = new Scheduler();
  assert.equal(await s.add("x", () => 7), 7);
  await assert.rejects(s.add("y", () => { throw new Error("sync"); }), /sync/);
  await assert.rejects(s.add("z", async () => { throw new Error("async"); }), /async/);
});
test("retries with backoff and log", T, async () => {
  const log = createLog(), s = new Scheduler({ log }), at = []; let n = 0;
  const r = await s.add("r", async () => { at.push(Date.now()); if (++n < 3) throw new Error("no"); return n; }, { retries: 3, backoff: 40 });
  assert.equal(r, 3);
  assert.ok(at[1] - at[0] >= 35 && at[1] - at[0] < 75, String(at[1] - at[0]));
  assert.ok(at[2] - at[1] >= 75 && at[2] - at[1] < 130, String(at[2] - at[1]));
  assert.deepEqual(log.all(), ["start r", "retry r", "start r", "retry r", "start r", "success r"]);
});
test("a pausing job takes no room", T, async () => {
  const s = new Scheduler(); let first = true; const t = Date.now();
  const a = s.add("a", async () => { if (first) { first = false; throw new Error("x"); } }, { retries: 1, backoff: 200 });
  await s.add("b", async () => {});
  assert.ok(Date.now() - t < 100);
  await a;
});
test("timeout, also when ignored", T, async () => {
  const log = createLog(), s = new Scheduler({ log }); let aborted = false;
  await assert.rejects(s.add("t", (signal) => { signal.addEventListener("abort", () => { aborted = true; }); return new Promise(() => {}); }, { timeout: 30 }), { name: "TimeoutError" });
  assert.ok(aborted);
  assert.equal(await s.add("next", () => 1), 1);
  assert.deepEqual(log.all().slice(0, 2), ["start t", "failure t"]);
});
test("cancel waiting, running, pausing", T, async () => {
  const log = createLog(), s = new Scheduler({ log });
  const c = [new AbortController(), new AbortController(), new AbortController()], why = new Error("stop");
  const running = quiet(s.add("run", () => new Promise(() => {}), { signal: c[0].signal }));
  let ran = false;
  const waiting = quiet(s.add("wait", () => { ran = true; }, { signal: c[1].signal }));
  await wait(5);
  c[1].abort(why); await assert.rejects(waiting, why);
  c[0].abort(why); await assert.rejects(running, why);
  let n = 0;
  const pausing = quiet(s.add("pause", () => { n++; throw new Error("x"); }, { retries: 5, backoff: 50, signal: c[2].signal }));
  await wait(15); c[2].abort(why); await assert.rejects(pausing, why);
  await wait(120);
  assert.equal(n, 1); assert.equal(ran, false);
  assert.equal(await s.add("after", () => 2), 2);
  assert.equal(log.all().filter((l) => l.startsWith("cancel ")).length, 3);
});
test("already cancelled never runs", T, async () => {
  const s = new Scheduler(); let ran = false;
  await assert.rejects(s.add("x", () => { ran = true; }, { signal: AbortSignal.abort(new Error("early")) }), /early/);
  await wait(5); assert.equal(ran, false);
});
test("idle", T, async () => {
  const s = new Scheduler(); await s.idle(); let n = 0;
  quiet(s.add("x", () => { if (++n < 2) throw new Error("x"); }, { retries: 1, backoff: 60 }));
  await s.idle(); assert.equal(n, 2);
});
test("the queue is still there", T, async () => { const q = new Queue(); q.add("a", async () => 1); assert.equal(await q.next(), 1); });
