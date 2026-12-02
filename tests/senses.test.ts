// What he notices (src/buddy/senses.ts): getting used to things, urges that steer daily life,
// and the two small detectors (app-switch storms, a cursor whizzing past his head).
import { test } from "node:test";
import assert from "node:assert/strict";
import { Senses, SwitchWatch, isFlick } from "../src/buddy/senses.ts";
import { scoreAll, type LifeCtx } from "../src/buddy/life.ts";

const M = 60_000;

test("habituation: startled, then annoyed, then fed up, then can't be bothered", () => {
  const s = new Senses();
  const r = [0, 1, 2, 3, 4, 5].map((i) => s.feel("covered", i * M));
  assert.deepEqual(r, ["fresh", "again", "fedUp", "fedUp", "ignore", "ignore"]);
});

test("habituation wears off after a quiet spell", () => {
  const s = new Senses();
  s.feel("covered", 0); s.feel("covered", M); s.feel("covered", 2 * M);
  assert.equal(s.feel("covered", 30 * M), "fresh");
});

test("each kind of thing is got used to separately, on its own clock", () => {
  const s = new Senses();
  s.feel("tossed", 0); s.feel("tossed", 10_000);
  assert.equal(s.feel("covered", 20_000), "fresh");
  assert.equal(s.feel("tossed", 30_000), "fedUp");
  assert.equal(s.feel("tossed", 10 * M), "fresh", "tosses are forgotten after 3 minutes");
});

test("the log keeps today's moments, capped", () => {
  const s = new Senses();
  for (let i = 0; i < 260; i++) s.feel("pet", i * 1000);
  assert.equal(s.log.length, 200);
  assert.equal(s.count("pet", 10_000, 259_000), 10);
});

test("urges apply, fade over their last third, then end", () => {
  const s = new Senses();
  s.urge("visit", 3, 9 * M, 0);
  assert.equal(s.urges(M).visit, 3);
  const fading = s.urges(7.5 * M).visit!;
  assert.ok(fading > 1 && fading < 3, `fading: ${fading}`);
  assert.equal(s.urges(9 * M).visit, undefined);
  s.urge("play", 0.3, M, 0);
  assert.ok(Math.abs(s.urges(10_000).play! - 0.3) < 1e-9);
  s.urge("play", 2, M, 20_000); // a newer urge replaces the old one
  assert.equal(s.urges(30_000).play, 2);
});

test("switch storm: fires once when it gets frantic, not for normal switching", () => {
  const w = new SwitchWatch(8, 20_000);
  const calm = [0, 5, 10, 15, 20, 25, 30, 35, 40].map((t) => w.add(t * 1000));
  assert.ok(!calm.some(Boolean));
  const w2 = new SwitchWatch(8, 20_000);
  const fast = Array.from({ length: 12 }, (_, i) => w2.add(i * 1500));
  assert.equal(fast.filter(Boolean).length, 1);
});

test("flick: fast and close counts; slow, far or landing on him doesn't", () => {
  const head = { x: 1000, y: 900 };
  assert.ok(isFlick({ x: 700, y: 880, t: 0 }, { x: 1300, y: 920, t: 100 }, head, 1), "whizzes past");
  assert.ok(!isFlick({ x: 700, y: 880, t: 0 }, { x: 1300, y: 920, t: 600 }, head, 1), "too slow");
  assert.ok(!isFlick({ x: 700, y: 300, t: 0 }, { x: 1300, y: 300, t: 100 }, head, 1), "too far away");
  assert.ok(!isFlick({ x: 700, y: 900, t: 0 }, { x: 1010, y: 900, t: 100 }, head, 1), "stops on him");
  assert.ok(isFlick({ x: 400, y: 880, t: 0 }, { x: 1600, y: 920, t: 100 }, head, 2), "scales with him");
});

function ctx(over: Partial<LifeCtx> = {}): LifeCtx {
  return {
    needs: { fun: 0.6, social: 0.85, curiosity: 0.6, rest: 0.8 },
    energy: 0.75, valence: 0.3, mode: "work", roam: true, onWindow: false, multiScreen: false,
    music: false, app: "other", phase: "early", since: {}, stillFor: 30, ...over,
  };
}

test("urges steer daily life: you're stuck, so he comes over", () => {
  const s = new Senses();
  assert.notEqual(scoreAll(ctx())[0].id, "visit");
  s.urge("visit", 3, 8 * M, 0);
  assert.equal(scoreAll(ctx({ urges: s.urges(M) }))[0].id, "visit");
});

test("urges steer daily life: deep focus keeps the showy stuff down", () => {
  const bored = ctx({ mode: "chill", needs: { fun: 0.05, social: 0.6, curiosity: 0.6, rest: 0.9 } });
  assert.equal(scoreAll(bored)[0].id, "play");
  const deep = { play: 0.3, explore: 0.35, visit: 0.2, stretchLegs: 0.5, lounge: 1.2 };
  assert.notEqual(scoreAll({ ...bored, urges: deep })[0].id, "play");
});
