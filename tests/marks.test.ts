import { test } from "node:test";
import assert from "node:assert/strict";
import { boundsOf, gripsOf, hit, inkOn, moved, pulled, stepOf, straight, unit, visibleText, type Mark } from "../src/studio/marks.ts";

const mark = (o: Partial<Mark>): Mark => ({ id: "a", t: "box", x: 100, y: 100, w: 200, h: 100, color: "#e5383b", size: 2, ...o });

test("a drag that starts inside a box draws there; a click inside picks the box up", () => {
  const m = mark({});
  assert.equal(hit(m, 200, 150, 1, 5, false), false);
  assert.equal(hit(m, 200, 150, 1, 5, true), true);
  assert.equal(hit(m, 101, 150, 1, 5, false), true);
  assert.equal(hit(m, 80, 150, 1, 5, true), false);
});

test("an arrow is picked up along its line, also when it points up and left", () => {
  const m = mark({ t: "arrow", x: 300, y: 300, w: -200, h: -200 });
  assert.ok(hit(m, 200, 200, 1, 5, false));
  assert.ok(!hit(m, 120, 280, 1, 5, true)); // in its box, far from its line
  assert.deepEqual(boundsOf(m, 1), { x: 100, y: 100, w: 200, h: 200 });
});

test("pulling a grip past the other side turns the box over, and an arrow keeps its other end", () => {
  assert.deepEqual((({ x, y, w, h }) => ({ x, y, w, h }))(pulled(mark({}), "se", 50, 60)), { x: 50, y: 60, w: 50, h: 40 });
  const a = pulled(mark({ t: "arrow" }), "a", 0, 0);
  assert.deepEqual([a.x + a.w, a.y + a.h], [300, 200]);
  assert.equal(gripsOf(mark({ t: "text" }), 1).length, 0);
});

test("moving a drawing takes every point along", () => {
  assert.deepEqual(moved(mark({ t: "pen", pts: [1, 2, 3, 4] }), 10, 20).pts, [11, 22, 13, 24]);
});

test("steps count themselves, so taking one away closes the gap", () => {
  const all = ["a", "b", "c"].map((id) => mark({ id, t: "num" }));
  assert.equal(stepOf(all, all[2]), 3);
  assert.equal(stepOf(all.filter((m) => m.id !== "b"), all[2]), 2);
});

test("Shift: a square, or an arrow in steps of 45°", () => {
  assert.deepEqual(straight("box", -30, 10), { w: -30, h: 30 });
  const a = straight("arrow", 100, 6);
  assert.ok(Math.abs(a.h) < 1e-9 && a.w > 100);
});

test("marks look the same size on a small snip and a whole screen, and their numbers can be read", () => {
  assert.equal(unit(300, 200), 1);
  assert.ok(unit(3840, 2160) > 3);
  assert.equal(inkOn("#ffb800"), "#1d1a1a");
  assert.equal(inkOn("#2a6df4"), "#ffffff");
});

test("Copy text leaves out what's covered or cut away, and puts no spaces into Chinese", () => {
  const w = (text: string, x: number, y: number) => ({ text, x, y, w: 0.1, h: 0.05 });
  const lines = [{ text: "user maya", words: [w("user", 0.1, 0.1), w("maya", 0.3, 0.1)] }, { text: "password=x", words: [w("password=x", 0.1, 0.5)] }, { text: "你好", words: [w("你", 0.1, 0.8), w("好", 0.2, 0.8)] }];
  assert.equal(visibleText(lines, [{ x: 0.12, y: 0.51, w: 0.02, h: 0.02 }], null), "user maya\n你好");
  assert.equal(visibleText(lines, [], { x: 0, y: 0, w: 0.25, h: 0.3 }), "user");
});
