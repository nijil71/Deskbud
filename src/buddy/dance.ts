// Dancing to the music that's playing. The host listens to the PC's sound output and finds the beat
// (src-tauri/src/beat.rs); this turns that into a dance that fits the song and lands on the beat.
//
//   BeatClock    a continuous beat count, smoothly locked to the host's beat estimates (10 a second)
//   chooseStyle  picks a dance from what the song sounds like: tempo, loudness, bass, brightness, busyness
//   dancePose    the moves themselves: a pure function of the beat count, so they hit the beat at any
//                frame rate (10 fps asleep-ish or 60 fps) and can be tested and rendered off-screen
//
// Styles, roughly by what dancers do to each kind of music (tempo ranges from DJ / producer BPM
// charts; they overlap, so loudness, bass and brightness break the ties):
//   sway    ballads and slow jams (< 85 BPM): weight shifts side to side over two beats, arms loose
//   chill   lo-fi, soft pop, acoustic: small nod, finger snaps on 2 and 4
//   groove  hip-hop, R&B, reggae, funk (85–112): knees and head bounce down on the beat, shoulders
//   bounce  pop, house, EDM, dance (112–135, or fast and bassy): little jumps landing on the beat, fist pumps
//   disco   bright, busy grooves at 112–135: the point up / point down, pointing to the sides, arms up
//   rock    fast and bright (> 135): headbang on the beat, air guitar, horns
// Within a style the move changes every 8 bars so it doesn't loop like a GIF; a drop (the song
// suddenly gets much louder) gets a big jump.
import type { Pose } from "./pose";

/** What the host sends about 10 times a second while music plays (see beat.rs `Groove`). */
export interface Groove {
  active: boolean; bpm: number; conf: number; next_ms: number; period_ms: number;
  loud: number; bass: number; bright: number; busy: number; drop: boolean; silent: boolean;
}

export type Style = "sway" | "chill" | "groove" | "bounce" | "disco" | "rock";
export const STYLES: Style[] = ["sway", "chill", "groove", "bounce", "disco", "rock"];

// ------------------------------------------------------------------ beat clock

/**
 * beats(t) is a smooth, never-backwards beat count: whole numbers fall on the beats. Each estimate
 * from the host nudges the phase (at most 6 % of a beat per update) and the tempo, so the dance
 * glides into sync instead of jumping. A different tempo (new song) re-locks at once.
 */
export class BeatClock {
  private t0 = 0;      // ms (performance.now time base)
  private b0 = 0;      // beat count at t0
  period = 0;          // ms per beat; 0 = not locked
  locked = false;

  beats(now: number) { return this.period > 0 ? this.b0 + (now - this.t0) / this.period : 0; }

  update(g: Groove, now: number) {
    if (!g.active || !(g.period_ms > 200 && g.period_ms < 1100)) return;
    const next = now + g.next_ms;
    if (!this.locked || Math.abs(g.period_ms / this.period - 1) > 0.08) {
      // (re)lock: the next beat lands on a whole number, and the count only ever moves forward
      // (moves are picked by beat number, so going back would restart one mid-dance)
      const cur = this.locked ? this.beats(now) : 0;
      const ahead = g.next_ms / g.period_ms;
      this.period = g.period_ms;
      this.t0 = now;
      this.b0 = Math.ceil(cur + ahead - 1e-9) - ahead;
      this.locked = true;
      return;
    }
    const b = this.beats(now);
    this.t0 = now; this.b0 = b;
    this.period += 0.15 * (g.period_ms - this.period);
    const at = this.beats(next);
    const err = Math.round(at) - at; // −0.5 … 0.5 beats
    // glide: never more than 6 % of a beat per update, and never so much that time runs backwards
    this.b0 += Math.max(-0.06, Math.min(0.06, err * 0.25));
  }

  reset() { this.locked = false; this.period = 0; }
}

// ------------------------------------------------------------------ choosing a dance

export interface Feel { bpm: number; loud: number; bass: number; bright: number; busy: number }

/** Average descriptors over the last few seconds of beat (the host's values jitter frame to frame). */
export class FeelMeter {
  private n = 0;
  f: Feel = { bpm: 0, loud: 0, bass: 0, bright: 0, busy: 0 };
  add(g: Groove) {
    if (!g.active) return;
    const a = this.n < 30 ? 1 / ++this.n : 1 / 30; // ~3 s running average at 10 updates/s
    for (const k of ["bpm", "loud", "bass", "bright", "busy"] as const) this.f[k] += a * (g[k] - this.f[k]);
  }
  get ready() { return this.n >= 20; }
  reset() { this.n = 0; }
}

/** A dance and how fast to move: `mul` 2 = moves at double the counted tempo (a driving song the
 *  tracker counts at half-time, like rock at 150 heard as 75). */
export interface Pick { style: Style; mul: 1 | 2 }

/**
 * Which dance fits right now (re-asked every 8 bars, so a quiet intro can grow into a big chorus).
 * Tuned on 24 Creative Commons songs with published tempos, from waltzes and lo-fi hip-hop to ska,
 * electro, surf rock and metal (beat.rs `real_songs`, cases in tests/dance.test.ts). What held up:
 * tempo decides most of it; "soft" (quiet and not bright) means the gentle moves; brightness only
 * separates rock at fast tempos (funk and electro are as bright as rock at mid tempos); busy, bright
 * grooves at disco tempo get disco.
 */
export function chooseStyle(f: Feel): Pick {
  const { loud, bright, busy } = f;
  let bpm = f.bpm, mul: 1 | 2 = 1;
  // driving music counted at half-time: busy, bright and loud, yet "slow"
  if (bpm < 88 && busy >= 6 && bright >= 0.5 && loud >= 0.7) { bpm *= 2; mul = 2; }
  const soft = loud < 0.5 && bright < 0.55;
  const style: Style =
    bpm < 88 ? (soft ? "chill" : "sway") :
    bpm < 112 ? (soft ? "chill" : "groove") :
    bpm < 136 ? (soft ? "chill" : busy >= 5.5 && bright >= 0.6 ? "disco" : "bounce") :
    bright >= 0.7 ? "rock" : soft ? "chill" : "bounce";
  return { style, mul };
}

// ------------------------------------------------------------------ the moves

const TAU = Math.PI * 2;
/** 1 on the beat, easing to 0 halfway between beats (smooth, symmetric). */
const onBeat = (ph: number) => 0.5 + 0.5 * Math.cos(TAU * ph);
/** A sharp hit on the beat that relaxes over the rest of it (headbang, punches). It peaks 0.08 of
 *  a beat after the beat (40 ms at 120 BPM: still "on" it to the eye, which forgives about 50 ms)
 *  so it never teleports between two frames, and it's back to 0 by the next beat. */
const HIT = 0.08;
const hit = (ph: number) => (ph < HIT ? Math.sin((Math.PI / 2) * (ph / HIT)) : Math.exp(-(ph - HIT) * 7)) * (1 - Math.exp(-(1 - ph) * 30));
const smooth = (k: number) => { const c = Math.max(0, Math.min(1, k)); return c * c * (3 - 2 * c); };
/** For moves that alternate arms every beat: how raised the arm whose beats are `offset`, `offset`+2, …
 *  is (0..1). Up for its own beat, down during the other arm's, rising again just before its next
 *  one, so one arm comes down while the other goes up instead of swapping in a frame. */
const raised = (beats: number, offset: number) => {
  const e = (((beats - offset) % 2) + 2) % 2;
  if (e < 1) return 1;
  if (e < 1.35) return 1 - smooth((e - 1) / 0.35);
  if (e < 1.65) return 0;
  return smooth((e - 1.65) / 0.35);
};
/** Up between beats, down on the beat: a little hop that lands on it. */
const hop = (ph: number) => Math.sin(Math.PI * ph);
const lerp = (a: number, b: number, k: number) => a + (b - a) * k;

export interface DanceCtx {
  /** 0..1 how hard to dance (follows the song's loudness) */
  energy: number;
  /** beats since a drop started (Infinity if none recently) */
  sinceDrop: number;
}

/** Move variants per style, cycled every 8 bars. */
const MOVES: Record<Style, number> = { sway: 2, chill: 2, groove: 3, bounce: 3, disco: 3, rock: 2 };
export const SECTION = 32; // beats per move (8 bars of 4)

/**
 * Write the dance for `beats` (continuous; whole numbers are beats) into the pose. Only touches the
 * channels a dance owns; the caller starts from a neutral pose.
 */
export function dancePose(p: Pose, style: Style, beats: number, ctx: DanceCtx) {
  const sec = Math.floor(beats / SECTION);
  const move = ((sec % MOVES[style]) + MOVES[style]) % MOVES[style];
  // blend into the next move over the last beat of a section
  const into = beats - sec * SECTION - (SECTION - 1);
  if (into > 0) {
    const a = { ...p }, b = { ...p };
    MOVE_FNS[style](a, beats, move, ctx);
    MOVE_FNS[style](b, beats, (move + 1) % MOVES[style], ctx);
    mix(p, a, b, into * into * (3 - 2 * into));
  } else MOVE_FNS[style](p, beats, move, ctx);
  if (ctx.sinceDrop < 4) dropJump(p, ctx.sinceDrop);
}

const MIXED = ["x", "y", "rot", "sx", "sy", "torso", "hipY", "head", "headX", "headY", "lookX", "lookY", "aL1", "aL2", "aR1", "aR2", "lL1", "lL2", "lR1", "lR2"] as const;
function mix(p: Pose, a: Pose, b: Pose, k: number) {
  for (const key of MIXED) (p as any)[key] = lerp(a[key], b[key], k);
  const pick = k < 0.5 ? a : b;
  p.eyeMode = pick.eyeMode; p.mouth = pick.mouth;
}

type MoveFn = (p: Pose, beats: number, move: number, ctx: DanceCtx) => void;

const MOVE_FNS: Record<Style, MoveFn> = {
  // ballads: lean into one side for a beat, then the other; head counter-tilts. Move 1: arms up, slow wave.
  sway(p, beats, move, { energy }) {
    const s = Math.sin(Math.PI * beats); // one side per beat, a full sway every two
    const a = 0.7 + 0.3 * energy;
    p.x = s * 7 * a; p.rot = s * 4 * a; p.torso = s * 3 * a; p.head = -s * 5 * a;
    p.hipY = (1 - Math.abs(s)) * 2 * a; // dips through the middle
    p.lL2 = Math.max(0, -s) * 14 * a; p.lR2 = Math.max(0, s) * 14 * a; // the unweighted knee softens
    p.eyeMode = "closed"; p.mouth = "smile";
    if (move === 0) {
      p.aL1 = 14 + s * 10; p.aL2 = 18 + Math.max(0, s) * 14;
      p.aR1 = 14 - s * 10; p.aR2 = 18 + Math.max(0, -s) * 14;
    } else {
      // lighters up: both arms overhead, swaying with the body
      p.aL1 = 150 + s * 10; p.aL2 = 12 - s * 6;
      p.aR1 = 150 - s * 10; p.aR2 = 12 + s * 6;
      p.mouth = "o";
    }
  },

  // lo-fi / soft: small nod on every beat, finger snaps on 2 and 4 (alternating hands per section)
  chill(p, beats, move, { energy }) {
    const ph = beats - Math.floor(beats), n = Math.floor(beats);
    const d = onBeat(ph);
    const s = Math.sin(Math.PI * beats * 0.5); // slow sway over four beats
    const a = 0.6 + 0.4 * energy;
    p.head = (5 * d + s * 2) * a; p.headY = 1.5 * d * a; p.hipY = 1.5 * d * a; p.torso = s * 2 * a; p.x = s * 3 * a;
    p.eyeMode = "closed"; p.mouth = "smile";
    const snap = n % 2 === 1 ? hit(ph) : 0; // 2 and 4
    const R = move === 0;
    const up = 70 + 10 * energy;
    if (R) { p.aR1 = up - snap * 12; p.aR2 = 70 + snap * 20; p.aL1 = 10; p.aL2 = 12; }
    else { p.aL1 = up - snap * 12; p.aL2 = 70 + snap * 20; p.aR1 = 10; p.aR2 = 12; }
    p.lR2 = d * 8; // foot tap
  },

  // hip-hop / R&B / funk: knees and head drop on the beat. Moves: point & nod · shoulder bounce · two-step
  groove(p, beats, move, { energy }) {
    const ph = beats - Math.floor(beats), n = Math.floor(beats);
    const a = 0.6 + 0.4 * energy;
    const d = onBeat(ph);
    p.hipY = 7 * d * a; p.sy = 1 - 0.035 * d * a; p.sx = 1 + 0.02 * d * a;
    p.lL2 = 18 * d * a; p.lR2 = 18 * d * a; p.lL1 = 8 * d * a; p.lR1 = 8 * d * a; // knees bend forward
    p.head = 12 * d * a - 2; p.headY = 3 * d; p.torso = 6 * d * a;
    p.eyeMode = "squint"; p.mouth = "smile";
    if (move === 0) {
      // one hand up by his head, forearm dipping on the beat; the other hand loose
      p.aR1 = 118; p.aR2 = 34 + 28 * d * a;
      p.aL1 = 14 + 10 * d; p.aL2 = 26;
    } else if (move === 1) {
      // shoulders: one side pops up on each beat, the body tips with it
      const side = n % 2 === 0 ? 1 : -1;
      const sh = hit(ph) * a;
      p.aL1 = 14 + (side > 0 ? 32 * sh : 0); p.aL2 = 30 + (side > 0 ? 36 * sh : 0);
      p.aR1 = 14 + (side < 0 ? 32 * sh : 0); p.aR2 = 30 + (side < 0 ? 36 * sh : 0);
      p.rot = side * 4 * sh; p.head += side * -5 * sh;
    } else {
      // two-step: step out to a side on each beat, arms swinging the other way
      const side = n % 2 === 0 ? 1 : -1;
      const step = Math.sin(Math.PI * ph);
      const swing = side * step;
      p.x = swing * 7 * a;
      if (side > 0) { p.lR1 = -10 * step; p.lR2 = 26 * step; } else { p.lL1 = -10 * step; p.lL2 = 26 * step; }
      p.aL1 = 20 - swing * 14; p.aR1 = 20 + swing * 14; p.aL2 = 50; p.aR2 = 50;
      p.rot = -swing * 2 * a;
    }
  },

  // pop / house / EDM: hop landing on every beat. Moves: fist pump · raise the roof · jump & clap
  bounce(p, beats, move, { energy }) {
    const ph = beats - Math.floor(beats), n = Math.floor(beats);
    const a = 0.55 + 0.45 * energy;
    const h = hop(ph);
    const land = hit(ph);
    p.y = -h * 12 * a; p.sy = 1 - 0.07 * land * a + 0.04 * h * a; p.sx = 2 - p.sy;
    p.lL2 = 18 * h + 10 * land; p.lR2 = 18 * h + 10 * land; p.lL1 = -6 * h; p.lR1 = 6 * h;
    p.head = 4 * land; p.eyeMode = "happy"; p.mouth = "grin";
    if (move === 0) {
      // fist pump: right arm punches up on one beat, left on the next
      const rR = raised(beats, 0), rL = raised(beats, 1);
      const punch = hit(ph) * 14;
      p.aR1 = lerp(25, 132, rR) + (rR === 1 && n % 2 === 0 ? punch : 0); p.aR2 = lerp(70, 30, rR);
      p.aL1 = lerp(25, 132, rL) + (rL === 1 && n % 2 === 1 ? punch : 0); p.aL2 = lerp(70, 30, rL);
    } else if (move === 1) {
      // raise the roof: palms up, pushing on each beat
      const push = hit(ph);
      p.aL1 = 118 + 24 * push; p.aL2 = 34; p.aR1 = 118 + 24 * push; p.aR2 = 34;
    } else {
      // hands come together overhead on 2 and 4, open up on 1 and 3
      const clap = n % 2 === 1 ? hit(ph) : 0;
      p.aL1 = 142 - 24 * clap; p.aR1 = 142 - 24 * clap;
      p.aL2 = 34; p.aR2 = 34;
    }
  },

  // disco: point up to one side, then down across, hip sway; rolling arms; side-step & clap
  disco(p, beats, move, { energy }) {
    const ph = beats - Math.floor(beats), n = Math.floor(beats);
    const a = 0.6 + 0.4 * energy;
    const s = Math.sin(Math.PI * beats); // hips one way per beat
    p.x = s * 5 * a; p.rot = s * 3 * a; p.torso = -s * 3 * a;
    p.hipY = onBeat(ph) * 2.5 * a;
    p.lL2 = Math.max(0, s) * 16; p.lR2 = Math.max(0, -s) * 16;
    p.eyeMode = "happy"; p.mouth = "grin";
    if (move === 0) {
      // the point: up-and-out on beats 1-2, down-and-across on 3-4 (left hand on hip)
      const up = Math.floor(n / 2) % 2 === 0;
      const k = smooth((beats % 2) / 0.5); // swings into the pose over the first half of a beat
      p.aR1 = up ? lerp(-40, 145, k) : lerp(145, -40, k);
      p.aR2 = up ? lerp(-10, 34, k) : lerp(34, -10, k);
      p.aL1 = 35; p.aL2 = -95; // hand on hip
      const lean = up ? lerp(1, -1, k) : lerp(-1, 1, k);
      p.head = lean * 6; p.lookY = lean * 0.45;
    } else if (move === 1) {
      // point out to one side for two beats, then the other; the free hand on the hip
      const right = Math.floor(n / 2) % 2 === 0;
      const k = smooth((beats % 2) / 0.6); // the elbow travels a long way: give it over half a beat
      const pointR = right ? k : 1 - k; // how far the right arm is out (the left does the opposite)
      p.aR1 = lerp(35, 145, pointR); p.aR2 = lerp(-95, 70, pointR);
      p.aL1 = lerp(35, 145, 1 - pointR); p.aL2 = lerp(-95, 70, 1 - pointR);
      p.head = (pointR - 0.5) * 8; p.rot += (pointR - 0.5) * 4;
    } else {
      // both arms up, swaying over the head with the hips
      p.aL1 = 140 + s * 8; p.aR1 = 140 - s * 8;
      p.aL2 = 34 + s * 16; p.aR2 = 34 - s * 16;
      p.x = s * 8 * a;
    }
  },

  // rock: headbang on the beat. Moves: air guitar · horns up
  rock(p, beats, move, { energy }) {
    const ph = beats - Math.floor(beats), n = Math.floor(beats);
    const a = 0.65 + 0.35 * energy;
    const bang = hit(ph) * a;
    p.head = 16 * bang - 4; p.headY = 4 * bang; p.torso = 9 * bang; p.hipY = 3 * bang;
    p.lL1 = -9; p.lR1 = 9; p.lL2 = 10 * bang; p.lR2 = 10 * bang; // wide stance
    p.eyeMode = "closed"; p.mouth = bang > 0.4 ? "open" : "grin";
    if (move === 0) {
      // air guitar: left hand up the neck, right hand strums down on every beat
      p.aL1 = -60; p.aL2 = -35;
      p.aR1 = -20 - 30 * bang; p.aR2 = -60 + 20 * bang;
    } else {
      // horns up, pumping on the beat (left on even beats, right on odd)
      const rL = raised(beats, 0), rR = raised(beats, 1);
      p.aL1 = lerp(30, 145, rL) - (rL === 1 ? 20 * bang : 0); p.aL2 = lerp(60, 30, rL);
      p.aR1 = lerp(30, 145, rR) - (rR === 1 ? 20 * bang : 0); p.aR2 = lerp(60, 30, rR);
    }
  },
};

/** The song just dropped: one big jump, arms flung up, over about two beats. */
function dropJump(p: Pose, since: number) {
  const k = since < 2 ? Math.sin((Math.PI * since) / 2) : 0;
  if (k <= 0) return;
  p.y = Math.min(p.y, -30 * k);
  p.aL1 = lerp(p.aL1, 165, k); p.aR1 = lerp(p.aR1, 165, k); p.aL2 = lerp(p.aL2, 8, k); p.aR2 = lerp(p.aR2, 8, k);
  p.lL2 = lerp(p.lL2, 36, k); p.lR2 = lerp(p.lR2, 36, k);
  p.eyeMode = "wide"; p.mouth = "open";
}
