import test from "node:test";
import assert from "node:assert/strict";
import { Queue } from "../src/index.js";

test("runs jobs in order", async () => {
  const q = new Queue();
  q.add("a", async () => 1);
  q.add("b", async () => 2);
  assert.deepEqual([await q.next(), await q.next(), await q.next()], [1, 2, undefined]);
});
