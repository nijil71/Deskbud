import { test } from "node:test";
import assert from "node:assert/strict";
import { answerDigit, answeredLine, glideInset, moreLabel } from "../src/shared/bubble.ts";

test("a bubble glides from exactly where it was, at any size on screen", () => {
  const at = (left: number, top: number, right: number, bottom: number) => ({ left, top, right, bottom });
  assert.equal(glideInset(at(10, 10, 110, 60), at(10, 10, 110, 60), 1), "-1px -1px -1px -1px");
  // growing up and out from the tail: the old surface sits inside the new box
  assert.equal(glideInset(at(50, 60, 150, 100), at(0, 0, 200, 100), 1), "59px 49px -1px 49px");
  // shrinking: it starts outside
  assert.equal(glideInset(at(0, 0, 200, 100), at(50, 60, 150, 100), 1), "-61px -51px -1px -51px");
  // drawn at 80%: a screen pixel is more than one of its own
  assert.equal(glideInset(at(40, 0, 160, 80), at(0, 0, 200, 80), 0.8), "-1px 49px -1px 49px");
});

test("how many are waiting", () => {
  assert.equal(moreLabel(0), "");
  assert.equal(moreLabel(2), "2 more");
  assert.equal(moreLabel(12), "9+ more");
});

test("1 to 9 pick an answer; shortcuts and held keys don't", () => {
  assert.equal(answerDigit({ key: "3" }), 3);
  for (const e of [{ key: "0" }, { key: "a" }, { key: "Enter" }, { key: "1", ctrlKey: true }, { key: "1", altKey: true }, { key: "1", repeat: true }])
    assert.equal(answerDigit(e), 0, JSON.stringify(e));
});

test("what you allowed or denied fits on one line", () => {
  assert.equal(answeredLine(true, "Bash", "npm run build"), "Allowed: npm run build");
  assert.equal(answeredLine(false, "Bash", "\nrm -rf x\necho done"), "Denied: rm -rf x");
  assert.equal(answeredLine(true, "Edit", "C:\\shop\\src\\cart.ts"), "Allowed: Edit cart.ts");
  assert.equal(answeredLine(true, "mcp__mail__send", "to: a@b.c"), "Allowed: mcp__mail__send");
  assert.equal(answeredLine(true), "Allowed");
  assert.ok(answeredLine(true, "Bash", "x".repeat(500)).length < 75);
});
