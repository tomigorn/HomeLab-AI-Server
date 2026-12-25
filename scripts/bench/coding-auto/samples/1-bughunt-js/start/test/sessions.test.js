import test from "node:test";
import assert from "node:assert/strict";
import { Sessions } from "../src/sessions.js";

test("saves and loads", () => {
  const s = new Sessions();
  s.save("a", { user: 1 });
  assert.deepEqual(s.load("a"), { user: 1 });
  assert.equal(s.load("b"), null);
});
