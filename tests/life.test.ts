// Daily life (src/buddy/life.ts): needs run down, activities refill them, and the utility
// scores pick something that fits the moment. The day simulation plays activities back to back
// at their real lengths and checks he does a varied, sensible mix rather than one thing on repeat.
import { test } from "node:test";
import assert from "node:assert/strict";
import { Needs, utility, urgency, recency, scoreAll, choose, fxOf, type LifeCtx, type ActivityId } from "../src/buddy/life.ts";

const M = 60_000;

function ctx(over: Partial<LifeCtx> = {}): LifeCtx {
  return {
    needs: { fun: 0.7, social: 0.7, curiosity: 0.7, rest: 0.8 },
    energy: 0.75, valence: 0.3, mode: "work", roam: true, onWindow: false, multiScreen: false,
    music: false, app: "other", phase: "early", since: {}, stillFor: 30,
    ...over,
  };
}
const top = (c: LifeCtx) => scoreAll(c)[0].id;
const rank = (c: LifeCtx, id: ActivityId) => scoreAll(c).findIndex((s) => s.id === id);

test("needs drain at their own pace, and big gaps count as two minutes", () => {
  const n = new Needs({ fun: 1, social: 1, curiosity: 1, rest: 1 }, 0);
  for (let t = 1; t <= 11; t++) n.update(t * M);
  assert.ok(Math.abs(n.v.fun - 0.5) < 0.01, `fun after 11 min: ${n.v.fun}`);
  assert.ok(n.v.social > 0.85 && n.v.curiosity < n.v.social);
  assert.equal(n.v.rest, 1, "rest only changes with activity");
  const before = n.v.fun;
  n.update(11 * M + 8 * 3600_000); // laptop slept all night
  assert.ok(before - n.v.fun < 0.1, "an overnight gap counts as two minutes, not eight hours");
});

test("while you're away he naps: rest refills, the rest hold", () => {
  const n = new Needs({ fun: 0.4, social: 0.4, curiosity: 0.4, rest: 0.2 }, 0);
  for (let t = 1; t <= 10; t++) n.update(t * M, true);
  assert.ok(n.v.rest > 0.65);
  assert.equal(n.v.fun, 0.4);
});

test("bad saved values fall back to defaults", () => {
  const n = new Needs({ fun: NaN, rest: 7 } as any);
  assert.equal(n.v.fun, 0.7);
  assert.equal(n.v.rest, 1);
});

test("curves and compensation", () => {
  assert.ok(urgency(1) < 0.05 && urgency(0) === 1 && urgency(0.5) < 0.4 && urgency(0.2) > 0.6);
  assert.ok(recency(0, 60) < 0.05 && recency(60, 60) === 1);
  assert.equal(utility([1, 0.5, 0]), 0, "a zero vetoes");
  // more reasons shouldn't sink a score: five 0.8s stay comparable to one 0.8
  assert.ok(utility([0.8, 0.8, 0.8, 0.8, 0.8]) > 0.45);
});

test("choose: favours the best, sometimes the runner-up, never a vetoed one", () => {
  const scored = [{ id: "coffee" as const, score: 0.9 }, { id: "read" as const, score: 0.6 }, { id: "play" as const, score: 0 }];
  const n: Record<string, number> = {};
  for (let i = 0; i < 1000; i++) { const id = choose(scored, i / 1000); n[id] = (n[id] ?? 0) + 1; }
  assert.ok(n.coffee > 600 && n.read > 150 && !n.play, JSON.stringify(n));
  assert.equal(choose([], 0.5), "potter");
});

test("scenes: what wins fits the moment", () => {
  assert.equal(top(ctx({ music: true, needs: { fun: 0.4, social: 0.7, curiosity: 0.7, rest: 0.8 } })), "music");
  assert.equal(top(ctx({ app: "code" })), "workAlong");
  assert.equal(top(ctx({ needs: { fun: 0.7, social: 0.05, curiosity: 0.7, rest: 0.8 } })), "visit");
  const nosy = { fun: 0.7, social: 0.7, curiosity: 0.05, rest: 0.8 };
  assert.equal(top(ctx({ mode: "chill", needs: nosy })), "explore");
  assert.ok(["explore", "read"].includes(top(ctx({ needs: nosy }))), "in work mode a book will do");
  const tired = ctx({ energy: 0.2, phase: "over", needs: { fun: 0.6, social: 0.6, curiosity: 0.6, rest: 0.15 } });
  assert.ok(["nap", "coffee", "lounge"].includes(top(tired)), top(tired));
  assert.ok(rank(tired, "play") > 3, "too tired to juggle");
  const bored = ctx({ mode: "chill", needs: { fun: 0.05, social: 0.7, curiosity: 0.7, rest: 0.9 } });
  assert.equal(top(bored), "play");
});

test("hard limits: no roaming means no walking off; just done means not again", () => {
  const c = ctx({ roam: false, needs: { fun: 0.7, social: 0.05, curiosity: 0.05, rest: 0.8 } });
  const s = Object.fromEntries(scoreAll(c).map((x) => [x.id, x.score]));
  assert.equal(s.explore, 0);
  assert.equal(s.visit, 0);
  const again = ctx({ music: true, since: { music: 5 } });
  assert.notEqual(top(again), "music");
});

// rough real lengths of each activity, minutes
const LEN: Record<ActivityId, number> = {
  lounge: 0.5, coffee: 0.6, read: 0.5, play: 0.4, explore: 0.5, visit: 0.4, workAlong: 0.6, music: 0.6, nap: 1, stretchLegs: 0.3, potter: 0.15,
};

function day(over: Partial<LifeCtx>, minutes: number, seed = 1) {
  let r = seed;
  const rnd = () => ((r = (r * 16807) % 2147483647) / 2147483647);
  let t = 0;
  const needs = new Needs(null, 0);
  const last: Record<string, number> = {};
  let moved = 0;
  const counts: Record<string, number> = {};
  const time: Record<string, number> = {};
  const seq: string[] = [];
  while (t < minutes * M) {
    needs.update(t);
    const since = Object.fromEntries(Object.entries(last).map(([k, v]) => [k, (t - v) / 1000]));
    const c = ctx({ ...over, needs: { ...needs.v }, since, stillFor: (t - moved) / 1000 });
    const id = choose(scoreAll(c), rnd());
    counts[id] = (counts[id] ?? 0) + 1;
    time[id] = (time[id] ?? 0) + LEN[id];
    seq.push(id);
    t += LEN[id] * M;
    last[id] = t;
    if (["explore", "visit", "workAlong", "coffee", "stretchLegs"].includes(id)) moved = t;
    needs.update(t);
    needs.add(fxOf(id));
  }
  return { counts, time, seq, needs };
}

test("a simulated afternoon is varied, not one thing on repeat", () => {
  for (const mode of ["work", "chill"] as const) {
    const { counts, time, seq } = day({ mode }, 240);
    const total = Object.values(time).reduce((a, b) => a + b, 0);
    const share = (id: string) => (time[id] ?? 0) / total;
    const kinds = Object.keys(counts).length;
    assert.ok(kinds >= 7, `${mode}: only ${kinds} kinds: ${JSON.stringify(counts)}`);
    assert.ok(Math.max(...Object.values(time)) / total < 0.45, `${mode}: one activity dominates: ${JSON.stringify(time)}`);
    // the old complaint: "he only does little things". Calm time (sitting about, fidgets) stays a minority-ish
    assert.ok(share("lounge") + share("potter") < 0.62, `${mode}: too idle: ${JSON.stringify(time)}`);
    let run = 1, worst = 1;
    for (let i = 1; i < seq.length; i++) { run = seq[i] === seq[i - 1] ? run + 1 : 1; worst = Math.max(worst, run); }
    assert.ok(worst <= 3, `${mode}: same thing ${worst}× in a row`);
  }
});

test("over a long day his needs stay looked after", () => {
  const { needs } = day({ mode: "work" }, 480, 7);
  for (const [k, v] of Object.entries(needs.v)) if (k !== "social") assert.ok(v > 0.2, `${k} ran dry: ${v}`);
});

test("chill mode plays more than work mode", () => {
  const w = day({ mode: "work" }, 480, 3).counts, c = day({ mode: "chill" }, 480, 3).counts;
  const showy = (x: Record<string, number>) => (x.play ?? 0) + (x.explore ?? 0);
  assert.ok(showy(c) > showy(w), `work ${showy(w)} vs chill ${showy(c)}`);
});
