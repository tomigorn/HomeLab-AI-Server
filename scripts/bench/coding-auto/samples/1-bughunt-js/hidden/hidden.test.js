import test from "node:test";
import assert from "node:assert/strict";
import { Sessions } from "../src/sessions.js";

const at = (o = {}) => { const t = { ms: 1_000_000_000_000 }; return [t, new Sessions({ now: () => t.ms, ...o })]; };
test("alive just before the end", () => { const [t, s] = at({ ttl: 60 }); s.save("a", 1); t.ms += 59_900; assert.equal(s.load("a"), 1); });
test("gone at the end", () => { const [t, s] = at({ ttl: 60 }); s.save("a", 1); t.ms += 60_001; assert.equal(s.load("a"), null); });
test("gone at the end, whatever the milliseconds", () => { for (const off of [0, 1, 400, 499, 500, 501, 999]) { const [t, s] = at({ ttl: 10 }); t.ms += off; s.save("a", 1); t.ms += 10_001; assert.equal(s.load("a"), null, String(off)); } });
test("alive before the end, whatever the milliseconds", () => { for (const off of [0, 1, 400, 499, 500, 501, 999]) { const [t, s] = at({ ttl: 10 }); t.ms += off; s.save("a", 1); t.ms += 9_990; assert.equal(s.load("a"), 1, String(off)); } });
test("a used session stays", () => { const [, s] = at({ max: 2 }); s.save("a", 1); s.save("b", 2); s.load("a"); s.save("c", 3); assert.deepEqual([s.load("a"), s.load("b"), s.load("c")], [1, null, 3]); });
test("saving again throws nobody out", () => { const [, s] = at({ max: 2 }); s.save("a", 1); s.save("b", 2); s.save("b", 3); assert.deepEqual([s.load("a"), s.load("b"), s.count()], [1, 3, 2]); });
test("saving again counts as use", () => { const [, s] = at({ max: 2 }); s.save("a", 1); s.save("b", 2); s.save("a", 9); s.save("c", 3); assert.deepEqual([s.load("a"), s.load("b")], [9, null]); });
test("falsy data is data", () => { const [, s] = at(); s.save("z", 0); assert.equal(s.load("z"), 0); });
