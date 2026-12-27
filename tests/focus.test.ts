import { test } from "node:test";
import assert from "node:assert/strict";
import { spentMs, type FocusState } from "../src/services/focus.ts";

test("a focus round counts the minutes you did, not the ones you planned", () => {
  const at = 1_000_000, min = 60_000;
  const s = (x: Partial<FocusState>): FocusState => ({ phase: "work", endsAt: at + 20 * min, remaining: 0, total: 25 * min, round: 1, rounds: 4, paused: false, ...x });
  assert.equal(spentMs(s({}), at), 5 * min);
  assert.equal(spentMs(s({ endsAt: at }), at + 3000), 25 * min); // ran out while the PC was busy
  assert.equal(spentMs(s({ paused: true, remaining: 10 * min }), at), 15 * min);
  assert.equal(spentMs(s({ phase: "idle" }), at), 0);
});
