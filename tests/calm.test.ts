import { test } from "node:test";
import assert from "node:assert/strict";
import { roomFor } from "../src/buddy/budget.ts";
import { breakEveryFrom, breakParts, tookBreak, BREAK_DEFAULT } from "../src/buddy/breaks.ts";
import { balloonPath, formOf, inView, readMs, tabLabel, tuckMs } from "../src/shared/bubble.ts";

const chat = { chat: true }, offer = { chat: false }, MIN = 60_000;

test("small talk always leaves room for something you could use", () => {
  assert.equal(roomFor([], "work", true), true);
  assert.equal(roomFor([chat], "work", true), false); // 2 an hour: the second isn't for chatter
  assert.equal(roomFor([chat], "work", false), true);
  assert.equal(roomFor([chat, offer], "work", false), false);
  assert.equal(roomFor([], "quiet", false), false);
  assert.equal(roomFor([chat, chat, chat], "chill", true), true);
  assert.equal(roomFor([chat, chat, chat, chat], "chill", true), false);
});

test("one break of what's switched on, the quiet part last", () => {
  const on = (o: Record<string, boolean>) => ({ water: { on: !!o.water }, stretch: { on: !!o.stretch }, eyes: { on: !!o.eyes }, posture: { on: !!o.posture } });
  assert.deepEqual(breakParts(on({ water: true, stretch: true, eyes: true })), ["stretch", "water", "eyes"]);
  assert.deepEqual(breakParts(on({})), []);
});

test("an interval you had picked yourself is kept; the old defaults become an hour", () => {
  const old = (o: object) => ({ water: { on: true, every: 60 }, stretch: { on: true, every: 50 }, eyes: { on: true, every: 20 }, posture: { on: false, every: 45 }, ...o });
  assert.equal(breakEveryFrom(old({})), BREAK_DEFAULT);
  assert.equal(breakEveryFrom(undefined), BREAK_DEFAULT);
  assert.equal(breakEveryFrom(old({ water: { on: true, every: 90 } })), 90);
  assert.equal(breakEveryFrom(old({ eyes: { on: true, every: 10 } })), 30);
  assert.equal(breakEveryFrom(old({ posture: { on: false, every: 30 } })), BREAK_DEFAULT); // it was off
});

test("a break counts when you leave the keyboard soon after his", () => {
  assert.equal(tookBreak(2 * MIN, 90_000), true);
  assert.equal(tookBreak(2 * MIN, 5_000), false);
  assert.equal(tookBreak(11 * MIN, 90_000), false);
  assert.equal(tookBreak(1 * MIN, 8 * MIN), false); // you'd left before it began
});

test("he says short things and holds the rest", () => {
  assert.equal(formOf({ buttons: 0, rich: false, chars: 40 }), "talk");
  assert.equal(formOf({ buttons: 1, rich: false, chars: 10 }), "slip");
  assert.equal(formOf({ buttons: 0, rich: true, chars: 10 }), "slip");
  assert.equal(formOf({ buttons: 0, rich: false, chars: 200 }), "slip");
});

test("one button shows, unless that would hide an answer", () => {
  assert.deepEqual(inView([{}, { primary: true }, {}], "x.pdf"), [1]);
  assert.deepEqual(inView([{}, {}], "x.pdf"), [0]);
  assert.deepEqual(inView([{ primary: true }, {}], "Another round?"), [0, 1]);
  assert.deepEqual(inView([{ answer: "yes" }, { answer: "no" }, {}], "Claude wants to use Bash"), [0, 1]);
  assert.deepEqual(inView([{ answer: "no" }, {}], "Too long to show"), [0]); // no Allow to show, and none made up
  assert.deepEqual(inView([{ num: 1 }, { num: 2 }, { num: 3 }, { primary: true }, {}], "Which one?"), [0, 1, 2, 3]);
});

test("words stay as long as they take to read", () => {
  assert.equal(readMs(3), 2200);
  assert.ok(readMs(60) > readMs(20) && readMs(5000) === 9000);
  assert.ok(tuckMs(10) >= 9000 && tuckMs(120) > readMs(120));
  assert.equal(tabLabel("\n  Claude asks \nmore"), "Claude asks");
  assert.equal(tabLabel("a".repeat(50)).length, 30);
});

test("the balloon's outline is one closed line at any size, with or without a tail", () => {
  for (const [w, h] of [[44, 40], [208, 84], [256, 120]]) for (const tail of [null, { base: Math.min(34, w - 24), x: 2, y: h + 28, width: 20 }]) {
    const d = balloonPath(w, h, tail, 2.8, 1);
    assert.match(d, /^M.*Z$/);
    assert.ok(!/NaN|Infinity|undefined/.test(d), d);
  }
});
