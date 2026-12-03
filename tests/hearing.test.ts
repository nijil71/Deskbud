import { test } from "node:test";
import assert from "node:assert/strict";
import { addHeard, doseOf, EMPTY, hoursAllowed, hoursText, weekKey, LOUD_DB } from "../src/services/hearing.ts";

test("the WHO allowance: 80 dB for 40 h, half per +3 dB", () => {
  assert.equal(hoursAllowed(80), 40);
  assert.equal(hoursAllowed(83), 20);
  assert.equal(hoursAllowed(77), 80);
  assert.ok(Math.abs(hoursAllowed(92) - 2.5) < 1e-9);
  assert.equal(doseOf(40 * 3600, 80), 1);
  assert.equal(doseOf(3600, 83), 1 / 20);
  assert.equal(doseOf(0, 90), 0);
});

test("weeks start on Monday (ISO)", () => {
  assert.equal(weekKey(new Date(2026, 11, 3)), "2026-W49"); // Thu 3 Dec 2026
  assert.equal(weekKey(new Date(2026, 11, 6)), "2026-W49"); // Sun
  assert.equal(weekKey(new Date(2026, 11, 7)), "2026-W50"); // Mon
  assert.equal(weekKey(new Date(2027, 0, 1)), "2026-W53");
});

const at = (d: number, h = 12) => new Date(2026, 11, d, h);

test("adds up, and warns once when the week's allowance is used", () => {
  let st = EMPTY, warns = 0;
  // 86 dB: 10 h a week; 10 s at a time, quiet in between so "right now" never trips
  for (let i = 0; i < 3600 / 10 * 10; i++) {
    const r = addHeard(st, 10, 86, at(3));
    st = r.st;
    if (r.warn) { warns++; assert.equal(r.warn.kind, "week"); }
    if (i % 10 === 0) st = addHeard(st, 0, 0, at(3)).st;
  }
  assert.ok(Math.abs(st.dose - 1) < 0.01, String(st.dose));
  assert.equal(warns, 1, "once a week");
  assert.equal(st.secs, 36000);
  // next Monday it starts again
  const mon = addHeard(st, 10, 86, at(7)).st;
  assert.ok(mon.dose < 0.001);
  assert.equal(mon.week, "2026-W50");
});

test("very loud for three minutes: one warning a day", () => {
  let st = EMPTY;
  const kinds: string[] = [];
  for (let i = 0; i < 40; i++) { const r = addHeard(st, 10, LOUD_DB + 3, at(3)); st = r.st; if (r.warn) kinds.push(r.warn.kind); }
  assert.deepEqual(kinds, ["loud"], "after ~3 minutes, once");
  const r = addHeard(st, 10, LOUD_DB + 3, at(3, 18));
  assert.equal(r.warn, null, "not again today");
  let next = r.st;
  const k2: string[] = [];
  for (let i = 0; i < 20; i++) { const x = addHeard(next, 10, LOUD_DB + 3, at(4)); next = x.st; if (x.warn) k2.push(x.warn.kind); }
  assert.deepEqual(k2, ["loud"], "tomorrow again");
});

test("ordinary listening never warns", () => {
  let st = EMPTY;
  for (let i = 0; i < 360 * 3; i++) { const r = addHeard(st, 10, 75, at(3)); st = r.st; assert.equal(r.warn, null); } // 3 h at 75 dB
  assert.ok(st.dose < 0.05);
});

test("hours as text", () => {
  assert.equal(hoursText(2.5), "2 h 30 min");
  assert.equal(hoursText(2), "2 h");
  assert.equal(hoursText(0.75), "45 min");
  assert.equal(hoursText(0.001), "1 min");
});
