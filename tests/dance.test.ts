import { test } from "node:test";
import assert from "node:assert/strict";
import { BeatClock, FeelMeter, chooseStyle, dancePose, STYLES, SECTION, type Groove, type Style } from "../src/buddy/dance.ts";
import { basePose, NUMERIC_KEYS, type Pose } from "../src/buddy/pose.ts";

const groove = (o: Partial<Groove>): Groove => ({
  active: true, bpm: 120, conf: 0.6, next_ms: 0, period_ms: 500, loud: 0.8, bass: 0.5, bright: 0.6, busy: 5, drop: false, silent: false, ...o,
});

/** Deterministic jitter. */
function lcg(seed: number) { let s = seed; return () => ((s = (s * 1103515245 + 12345) % 2 ** 31) / 2 ** 31) * 2 - 1; }

/** Feed the clock like the host does (10 updates a second, each estimate a little off) and
 *  return the clock plus the true beat grid. */
function drive(periodMs: number, firstBeat: number, secs: number, jitterMs: number, clock = new BeatClock(), from = 0) {
  const r = lcg(7);
  for (let t = from; t < from + secs * 1000; t += 100) {
    const since = (((t - firstBeat) % periodMs) + periodMs) % periodMs;
    const next = periodMs - since + r() * jitterMs;
    clock.update(groove({ period_ms: periodMs * (1 + r() * 0.004), next_ms: next, bpm: 60_000 / periodMs }), t);
  }
  return clock;
}

const offBeat = (clock: BeatClock, t: number) => { const b = clock.beats(t); return Math.abs(b - Math.round(b)); };

test("beat clock: locks onto the beat (within ~15 ms) despite noisy estimates", () => {
  const clock = drive(500, 123, 6, 25);
  for (let k = 0; k < 8; k++) {
    const t = 123 + (13 + k) * 500; // true beats after 6 s
    assert.ok(offBeat(clock, t) < 0.03, `beat ${k}: off by ${(offBeat(clock, t) * 500).toFixed(1)} ms`);
  }
  assert.ok(Math.abs(clock.period - 500) < 3, `period ${clock.period}`);
});

test("beat clock: never runs backwards, and re-locks fast on a new tempo", () => {
  const clock = drive(500, 0, 5, 30);
  let last = -Infinity;
  for (let t = 0; t < 5000; t += 16) { const b = clock.beats(t + 5000); assert.ok(b >= last, `went back at ${t}`); last = b; }
  // a new song at 100 BPM, beats somewhere else entirely
  drive(600, 5217, 3, 20, clock, 5000);
  assert.ok(Math.abs(clock.period - 600) < 5, `period ${clock.period}`);
  assert.ok(offBeat(clock, 5217 + 600 * 6) < 0.04, `off by ${(offBeat(clock, 5217 + 600 * 6) * 600).toFixed(0)} ms`);
  // and it ignores estimates when there's no beat
  const p = clock.period;
  clock.update(groove({ active: false, period_ms: 300, next_ms: 10 }), 9000);
  assert.equal(clock.period, p);
});

test("beat clock: counting keeps going up across a re-lock (moves don't restart mid-dance)", () => {
  const clock = drive(500, 0, 3, 0);
  const before = clock.beats(3000);
  clock.update(groove({ period_ms: 700, next_ms: 200 }), 3000);
  assert.ok(clock.beats(3000) >= before - 1e-9, `${clock.beats(3000)} < ${before}`);
});

test("feel meter: waits for a few seconds of beat, then averages", () => {
  const m = new FeelMeter();
  for (let i = 0; i < 19; i++) m.add(groove({ bpm: 120, loud: 0.6 }));
  assert.ok(!m.ready);
  m.add(groove({ active: false, bpm: 999 }));
  assert.ok(!m.ready, "no-beat updates don't count");
  m.add(groove({ bpm: 120, loud: 0.6 }));
  assert.ok(m.ready);
  assert.ok(Math.abs(m.f.bpm - 120) < 1e-9 && Math.abs(m.f.loud - 0.6) < 1e-9);
});

// What the tracker heard in 24 Creative Commons songs with published tempos (beat.rs real_songs),
// and the dance each should get. [title, tempo heard, loud, bright, busy, style, moves at double time]
const SONGS: [string, number, number, number, number, Style, 1 | 2][] = [
  ["Aggressor (driving, 150 heard as 75)", 75, 0.80, 0.77, 7.0, "rock", 2],
  ["Blue Ska", 110.3, 0.97, 0.65, 5.5, "groove", 1],
  ["Burn The World (metal)", 175.7, 0.82, 0.77, 5.5, "rock", 1],
  ["Deuces (swing, miscounted)", 127.2, 0.54, 0.44, 5.5, "bounce", 1],
  ["Devonshire Waltz Andante", 84, 0.56, 0.35, 5.0, "sway", 1],
  ["Electro Cabello", 117.2, 0.61, 0.83, 5.5, "disco", 1],
  ["Exhilarate (rock)", 170.4, 0.82, 0.74, 3.5, "rock", 1],
  ["Feral Angel Waltz (miscounted)", 119.7, 0.83, 0.63, 6.5, "disco", 1],
  ["Happy Bee (surf)", 122.1, 0.93, 0.63, 4.0, "bounce", 1],
  ["I Got a Stick (funk)", 97, 0.72, 0.81, 7.0, "groove", 1],
  ["I Got a Stick, vocal", 97, 0.66, 0.83, 5.5, "groove", 1],
  ["Joey's Formal Waltz", 160.5, 0.41, 0.37, 5.0, "chill", 1],
  ["Joey's Formal Waltz, unscented", 160.4, 0.36, 0.35, 4.5, "chill", 1],
  ["March of the Spoons (quiet bit)", 85, 0.40, 0.35, 7.0, "chill", 1],
  ["Newer Wave (synth-pop)", 110.2, 0.97, 0.78, 5.5, "groove", 1],
  ["Night in Venice (calm jazz)", 115.5, 0.37, 0.29, 6.0, "chill", 1],
  ["On Hold for You (relaxed)", 114.7, 0.31, 0.51, 3.5, "chill", 1],
  ["Paradise Found (electronic)", 140.4, 0.96, 0.34, 3.5, "bounce", 1],
  ["Samba Isobel", 127.1, 0.69, 0.67, 6.0, "disco", 1],
  ["Sergio's Magic Dustbin", 90.3, 0.68, 0.55, 5.0, "groove", 1],
  ["Starting Out Waltz Vivace", 137.5, 0.77, 0.52, 9.5, "bounce", 1],
  ["Upbeat Forever (ska)", 165.1, 0.96, 0.67, 6.0, "bounce", 1],
  ["Valse Gymnopedie", 77, 0.68, 0.58, 3.5, "sway", 1],
  ["Vibing Over Venus (lo-fi hip-hop)", 94.7, 0.81, 0.38, 4.5, "groove", 1],
];

test("choosing a dance: real songs get a fitting style", () => {
  for (const [title, bpm, loud, bright, busy, style, mul] of SONGS) {
    const got = chooseStyle({ bpm, loud, bright, busy, bass: 0.5 });
    assert.deepEqual(got, { style, mul }, title);
  }
  // every style is reachable
  const seen = new Set(SONGS.map((s) => s[5]));
  for (const s of STYLES) assert.ok(seen.has(s), `${s} never chosen`);
});

test("choosing a dance: tempo bands and soft passages", () => {
  const f = (bpm: number, loud = 0.85, bright = 0.6, busy = 4) => chooseStyle({ bpm, loud, bright, busy, bass: 0.5 }).style;
  assert.equal(f(70), "sway");
  assert.equal(f(70, 0.3, 0.4), "chill");
  assert.equal(f(95), "groove");
  assert.equal(f(124), "bounce");
  assert.equal(f(124, 0.85, 0.7, 6), "disco");
  assert.equal(f(150, 0.85, 0.8), "rock");
  assert.equal(f(150, 0.85, 0.5), "bounce");
  assert.equal(f(124, 0.3, 0.4), "chill", "a quiet intro is gentle, whatever the tempo");
});

// ------------------------------------------------------------------ the moves

function poseAt(style: Style, beats: number, energy = 0.85, sinceDrop = Infinity): Pose {
  const p = basePose();
  dancePose(p, style, beats, { energy, sinceDrop });
  return p;
}

const LIMITS: Partial<Record<(typeof NUMERIC_KEYS)[number], [number, number]>> = {
  x: [-12, 12], y: [-32, 1], rot: [-8, 8], sx: [0.85, 1.15], sy: [0.85, 1.15], torso: [-12, 12], hipY: [-1, 9],
  head: [-14, 18], aL1: [-60, 170], aR1: [-60, 170], aL2: [-110, 100], aR2: [-110, 100],
  lL1: [-15, 20], lR1: [-15, 20], lL2: [0, 40], lR2: [0, 40],
};

for (const [label, fps] of [["10 fps (idle rate)", 10], ["60 fps", 60]] as const) {
  test(`moves stay in a sane range at ${label}, for every style, energy and drop`, () => {
    for (const style of STYLES) for (const energy of [0.25, 1]) {
      const bpm = 128, dt = 1 / fps;
      for (let t = 0; t < 140; t += dt) { // over four sections: every move and every blend
        const beats = (t * bpm) / 60;
        const p = poseAt(style, beats, energy, beats > 70 && beats < 74 ? beats - 70 : Infinity);
        for (const k of NUMERIC_KEYS) assert.ok(Number.isFinite(p[k]), `${style} ${k} at ${beats.toFixed(2)}`);
        for (const [k, [lo, hi]] of Object.entries(LIMITS)) {
          const v = (p as any)[k];
          assert.ok(v >= lo - 1e-9 && v <= hi + 1e-9, `${style} e${energy}: ${k} = ${v.toFixed(2)} at beat ${beats.toFixed(2)}`);
        }
      }
    }
  });
}

test("moves are smooth: nothing jumps between two frames at 60 fps (switching arms, moves or sections)", () => {
  const MAX_DEG = 22, MAX_PX = 4;
  for (const style of STYLES) for (const bpm of [80, 120, 128]) {
    let prev = poseAt(style, 0);
    for (let t = 1 / 60; t < 70; t += 1 / 60) {
      const beats = (t * bpm) / 60;
      const p = poseAt(style, beats);
      for (const k of ["aL1", "aL2", "aR1", "aR2", "lL1", "lL2", "lR1", "lR2", "head", "torso", "rot"] as const) {
        const d = Math.abs(p[k] - prev[k]);
        assert.ok(d <= MAX_DEG, `${style} @${bpm}: ${k} jumped ${d.toFixed(1)}° at beat ${beats.toFixed(2)}`);
      }
      for (const k of ["x", "y", "hipY"] as const) {
        const d = Math.abs(p[k] - prev[k]);
        assert.ok(d <= MAX_PX, `${style} @${bpm}: ${k} jumped ${d.toFixed(1)} px at beat ${beats.toFixed(2)}`);
      }
      prev = p;
    }
  }
});

/** Where in the beat (0..1) a channel peaks, averaged over several beats. */
function peakPhase(style: Style, key: keyof Pose, sign = 1, from = 4) {
  const phases: number[] = [];
  for (let b = from; b < from + 8; b++) {
    let best = -Infinity, at = 0;
    for (let i = 0; i < 100; i++) {
      const v = sign * (poseAt(style, b + i / 100) as any)[key];
      if (v > best + 1e-9) { best = v; at = i / 100; }
    }
    phases.push(at);
  }
  return phases;
}

test("moves land on the beat: hits peak right on it, hops land on it", () => {
  // groove: knees and head down on the beat
  for (const ph of peakPhase("groove", "hipY")) assert.ok(ph < 0.02 || ph > 0.98, `groove dips at ${ph}`);
  // rock: the headbang peaks within a tenth of a beat after it
  for (const ph of peakPhase("rock", "head")) assert.ok(ph <= 0.1, `headbang peaks at ${ph}`); // 0.08: see HIT
  // bounce: highest halfway between beats, feet on the floor on the beat
  for (const ph of peakPhase("bounce", "y", -1)) assert.ok(Math.abs(ph - 0.5) < 0.03, `bounce peaks at ${ph}`);
  for (let b = 4; b < 12; b++) assert.ok(Math.abs(poseAt("bounce", b).y) < 0.5, `in the air on beat ${b}`);
});

test("variety: the move changes every 8 bars, and a drop gets a big jump", () => {
  const sig = (p: Pose) => [p.aL1, p.aL2, p.aR1, p.aR2].map((v) => Math.round(v)).join(",");
  for (const style of ["groove", "bounce", "disco"] as Style[]) {
    const a = sig(poseAt(style, 4.5)), b = sig(poseAt(style, SECTION + 4.5)), c = sig(poseAt(style, 2 * SECTION + 4.5));
    assert.ok(a !== b && b !== c && a !== c, `${style}: ${a} | ${b} | ${c}`);
  }
  const normal = poseAt("groove", 9), dropped = poseAt("groove", 9, 0.85, 1);
  assert.ok(dropped.y < -25 && dropped.aL1 > 140, `drop: y ${dropped.y}, arms ${dropped.aL1}`);
  assert.ok(normal.y > -5);
  assert.equal(poseAt("groove", 9, 0.85, 5).y, normal.y, "the jump is over after a couple of beats");
});

test("energy: a quiet passage dances smaller than the chorus", () => {
  for (const style of STYLES) {
    let quiet = 0, loud = 0;
    for (let b = 4; b < 8; b += 0.05) {
      const q = poseAt(style, b, 0.25), l = poseAt(style, b, 1);
      quiet += Math.abs(q.hipY) + Math.abs(q.x) + Math.abs(q.y) + Math.abs(q.head);
      loud += Math.abs(l.hipY) + Math.abs(l.x) + Math.abs(l.y) + Math.abs(l.head);
    }
    assert.ok(loud > quiet, `${style}: ${loud.toFixed(0)} vs ${quiet.toFixed(0)}`);
  }
});
