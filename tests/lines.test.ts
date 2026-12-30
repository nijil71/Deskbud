// His lines (src/buddy/lines.ts + lines.data.ts): the most specific line that fits wins, nothing
// repeats for two days, and the line data itself is well-formed.
import { test } from "node:test";
import assert from "node:assert/strict";
import { Lines, matches, specificity, fill, REPEAT_MS, type Facts, type Line } from "../src/buddy/lines.ts";
import { LINES, CHANCE, FACT_KEYS } from "../src/buddy/lines.data.ts";

const T0 = new Date(2026, 11, 2, 10, 0).getTime();

function facts(over: Facts = {}): Facts {
  return {
    hour: 10, phase: "early", dow: 2, mode: "work", app: "other", work: "working", energy: 0.75, valence: 0.3,
    fun: 0.7, social: 0.7, curiosity: 0.7, rest: 0.8, lowest: "fun", music: false, song: "", late: false,
    name: "", days: 12, weather: "", temp: null, coffees: 1, naps: 0, reads: 0, explores: 0, visits: 0, plays: 0,
    pets: 0, tossed: 0, covered: 0, stuckTimes: 0, storms: 0, onWindow: false, multiScreen: false, ...over,
  };
}

test("conditions: values, ranges, sets, not", () => {
  const l = (when: Line["when"]): Line => ({ c: "x", t: "x", when });
  const f = facts({ coffees: 3, app: "code" });
  assert.ok(matches(l({ coffees: 3 }), f));
  assert.ok(matches(l({ coffees: { gte: 3, lt: 4 } }), f));
  assert.ok(!matches(l({ coffees: { gt: 3 } }), f));
  assert.ok(matches(l({ app: { in: ["code", "terminal"] } }), f));
  assert.ok(!matches(l({ app: { not: "code" } }), f));
  assert.ok(!matches(l({ temp: { lt: 5 } }), f), "unknown temperature isn't cold");
  assert.equal(specificity(l({ a: 1, b: 2 })), 2);
});

test("placeholders: filled, and a line naming a missing fact never shows", () => {
  assert.equal(fill("Hi {name}, coffee {coffees}", { name: "Sam", coffees: 2 }), "Hi Sam, coffee 2");
  const named: Line = { c: "x", t: "Morning, {name}." };
  assert.ok(!matches(named, facts({ name: "" })));
  assert.ok(matches(named, facts({ name: "Sam" })));
});

test("the most specific line wins: third coffee", () => {
  const L = new Lines(LINES);
  assert.equal(L.pick("coffee", facts({ coffees: 3 }), T0)!.text, "Third coffee. Don't tell anyone.");
  assert.match(L.pick("coffee", facts({ coffees: 5 }), T0)!.text, /number 5/);
});

test("you're stuck: the visit line is about that", () => {
  const L = new Lines(LINES);
  const t = L.pick("visit", facts({ work: "stuck" }), T0)!.text;
  assert.match(t, /stuck|sit here|crack it|Rough/i, t);
});

test("reactions follow how fed up he is", () => {
  const L = new Lines(LINES);
  assert.match(L.pick("covered", facts({ r: "again" }), T0)!.text, /Again|purpose/);
  assert.match(L.pick("tossed", facts({ r: "ignore" }), T0)!.text, /Again! Again|fun now/);
  assert.equal(L.pick("tossed", facts({ r: "fresh" }), T0), null, "the first toss is just a dizzy face");
});

test("no repeats for two days; falls back to the next best; then quiet", () => {
  const L = new Lines(LINES);
  const f = facts({ coffees: 3 });
  const first = L.pick("coffee", f, T0)!;
  L.mark(first.line, T0);
  const second = L.pick("coffee", f, T0 + 60_000)!;
  assert.notEqual(second.text, first.text);
  assert.equal(L.pick("coffee", f, T0 + REPEAT_MS)!.text, first.text, "back after two days");
  // a tiny database runs dry instead of repeating
  const tiny = new Lines([{ c: "x", t: "only" }]);
  tiny.mark(tiny.pick("x", {}, T0)!.line, T0);
  assert.equal(tiny.pick("x", {}, T0 + 1000), null);
});

test("once a day / once ever", () => {
  const L = new Lines([{ c: "x", t: "daily", once: "day" }, { c: "y", t: "ever", once: "ever" }]);
  L.mark(L.pick("x", {}, T0)!.line, T0);
  assert.equal(L.pick("x", {}, T0 + 3600_000), null);
  assert.ok(L.pick("x", {}, T0 + 86_400_000 * 2 + 1));
  L.mark(L.pick("y", {}, T0)!.line, T0);
  assert.equal(L.pick("y", {}, T0 + 400 * 86_400_000), null);
});

test("the said-lines record stays small", () => {
  const db = Array.from({ length: 500 }, (_, i) => ({ c: "x", t: `l${i}` }));
  const L = new Lines(db);
  db.forEach((l, i) => L.mark(l, T0 + i));
  assert.equal(Object.keys(L.used).length, 400);
  assert.ok(!("l0" in L.used) && "l499" in L.used, "oldest dropped first");
});

test("line data: known facts only, a chance for every concept, short, no duplicates", () => {
  const known = new Set(FACT_KEYS);
  const seen = new Set<string>();
  for (const l of LINES) {
    for (const k of Object.keys(l.when ?? {})) assert.ok(known.has(k), `unknown fact "${k}" in: ${l.t}`);
    for (const m of l.t.matchAll(/\{(\w+)\}/g)) assert.ok(known.has(m[1]), `unknown placeholder {${m[1]}} in: ${l.t}`);
    assert.ok(l.c in CHANCE, `no CHANCE for concept "${l.c}"`);
    assert.ok(l.t.length <= 80, `too long for a bubble: ${l.t}`);
    assert.ok(!seen.has(l.t), `duplicate: ${l.t}`);
    assert.ok(!/\p{Extended_Pictographic}/u.test(l.t), `no emoji in his lines: ${l.t}`);
    seen.add(l.t);
  }
});

test("every concept has a line for an ordinary moment (no name set)", () => {
  const L = new Lines(LINES);
  const reaction: Record<string, Facts> = { covered: { r: "fresh" }, tossed: { r: "fedUp" } };
  for (const c of Object.keys(CHANCE)) if (c !== "recall") assert.ok(L.pick(c, facts(reaction[c] ?? {}), T0), `nothing to say for ${c}`); // recall needs history
});

test("over a day of chatter, specific lines get their turn but generic ones still show", () => {
  const L = new Lines(LINES);
  const said: string[] = [];
  let t = T0;
  for (let i = 0; i < 30; i++) {
    t += 12 * 60_000;
    const p = L.pick("quip", facts({ app: i % 3 ? "code" : "browser", phase: i < 10 ? "start" : i < 20 ? "mid" : "wrap", dow: 5 }), t, (i * 0.37) % 1);
    if (!p) break;
    L.mark(p.line, t);
    said.push(p.text);
  }
  assert.equal(new Set(said).size, said.length, "never the same line twice in a day");
  assert.equal(said.length, 30, `ran dry after ${said.length}`);
  assert.ok(said.includes("It's Friday. I've already put my book away."));
});
