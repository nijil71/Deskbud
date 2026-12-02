// Why the buddy does what he does: a few needs that run down over time, and activities that
// refill them, chosen by utility scoring (The Sims' "motives" + Dave Mark's Infinite Axis Utility
// System). Instead of rolling dice over ~20 single animations, he picks an *activity* because a
// need is getting low ("he's tired, so he goes for a coffee"); routines.ts plays it out as
// several steps at a place on the desktop. Pure logic, no DOM or Tauri: tests/life.test.ts runs it.

export type Need = "fun" | "social" | "curiosity" | "rest";
export const NEEDS: Need[] = ["fun", "social", "curiosity", "rest"];

/** Fullness 0 (urgent) … 1 (satisfied). */
export type NeedLevels = Record<Need, number>;

/** How long each need takes to run from full to empty on its own, in minutes. Rest doesn't drain
 *  by itself: moving tires him (activity effects), sitting restores it. */
const EMPTY_IN: Record<Need, number> = { fun: 22, social: 90, curiosity: 28, rest: Infinity };

const clamp01 = (x: number) => Math.max(0, Math.min(1, x));
const smooth = (x: number) => { const k = clamp01(x); return k * k * (3 - 2 * k); };

export class Needs {
  v: NeedLevels;
  private at: number;
  constructor(init?: Partial<NeedLevels> | null, now = Date.now()) {
    this.v = { fun: 0.7, social: 0.7, curiosity: 0.7, rest: 0.9 };
    for (const n of NEEDS) if (typeof init?.[n] === "number" && isFinite(init[n]!)) this.v[n] = clamp01(init[n]!);
    this.at = now;
  }

  /** Run the needs down for the time since the last update. While you're away he naps, so rest
   *  refills and the rest hold still (he doesn't come back starved). Big gaps (the PC slept, the
   *  app was closed) count as at most two minutes. */
  update(now = Date.now(), away = false) {
    const min = Math.min(2, Math.max(0, now - this.at) / 60_000);
    this.at = now;
    if (!min) return;
    if (away) { this.v.rest = clamp01(this.v.rest + min / 20); return; }
    for (const n of NEEDS) this.v[n] = clamp01(this.v[n] - min / EMPTY_IN[n]);
  }

  /** An activity (or you) changed how he feels: + fills, − drains. */
  add(fx: Partial<NeedLevels>, k = 1) {
    for (const n of NEEDS) if (fx[n]) this.v[n] = clamp01(this.v[n] + fx[n]! * k);
  }

  /** 0 (all needs met) … 1 (all empty): coloured into his mood a little. */
  get lack() { return NEEDS.reduce((a, n) => a + (1 - this.v[n]), 0) / NEEDS.length; }

  /** The most pressing need, for debugging and the menu. */
  get lowest(): Need { return NEEDS.reduce((a, n) => (this.v[n] < this.v[a] ? n : a), NEEDS[0]); }
}

// ------------------------------------------------------------------ response curves

/** A need's pull: barely there when it's full, rising more steeply as it empties. */
export const urgency = (fullness: number) => 0.04 + 0.96 * (1 - clamp01(fullness)) ** 1.6;
/** 0 right after an activity, back to 1 once its cooldown has passed (s-curve, no cliff). */
export const recency = (sinceS: number, cooldownS: number) => 0.02 + 0.98 * smooth(sinceS / cooldownS);
/** 0 below lo, 1 above hi, smooth between. */
export const ramp = (x: number, lo: number, hi: number) => smooth((x - lo) / (hi - lo));

/** Multiply considerations, then make up for how many there are: a product of many 0.8s would
 *  otherwise sink towards 0 and punish activities just for having more reasons (Dave Mark's
 *  compensation factor). Any 0 still vetoes. */
export function utility(cons: number[]): number {
  if (!cons.length) return 0;
  let s = 1;
  for (const c of cons) s *= clamp01(c);
  if (s <= 0) return 0;
  const mod = 1 - 1 / cons.length;
  return s + (1 - s) * mod * s;
}

// ------------------------------------------------------------------ what he knows when choosing

export type ShiftPhase = "night" | "before" | "start" | "early" | "mid" | "late" | "wrap" | "over";
export type AppKind = "code" | "office" | "browser" | "video" | "teams" | "mail" | "terminal" | "files" | "other";

export interface LifeCtx {
  needs: NeedLevels;
  /** mood energy (clock-driven, 0 sleepy … 1 lively) and valence (−1 glum … 1 delighted) */
  energy: number;
  valence: number;
  mode: "work" | "chill";
  roam: boolean;
  onWindow: boolean;
  multiScreen: boolean;
  music: boolean;
  app: AppKind;
  phase: ShiftPhase;
  /** seconds since each activity last ran (missing = never) */
  since: Record<string, number>;
  /** seconds since he last walked anywhere */
  stillFor: number;
  /** what he's noticed lately makes some things more (>1) or less (<1) appealing (senses.ts) */
  urges?: Partial<Record<ActivityId, number>>;
}

export type ActivityId =
  | "lounge" | "coffee" | "read" | "play" | "explore" | "visit" | "workAlong" | "music" | "nap" | "stretchLegs" | "potter";

export interface ActivityDef {
  id: ActivityId;
  /** what a full run does to his needs */
  fx: Partial<NeedLevels>;
  /** considerations, each 0..1 (0 vetoes) */
  score(c: LifeCtx): number[];
  /** overall preference, multiplied after the considerations */
  weight: number;
}

const since = (c: LifeCtx, id: string) => c.since[id] ?? 1e9;
const isWork = (a: AppKind) => a === "code" || a === "office" || a === "terminal";
const lateDay = (p: ShiftPhase) => p === "over" || p === "night";
/** in work mode he keeps the big, showy things down */
const calmFactor = (c: LifeCtx, work: number) => (c.mode === "chill" ? 1 : work);

export const ACTIVITIES: ActivityDef[] = [
  { // sit down somewhere for a while, look about: the default when nothing's pressing
    id: "lounge", weight: 0.6, fx: { rest: 0.25 },
    score: (c) => [Math.max(0.15, urgency(c.needs.rest)), 0.6 + 0.4 * (1 - c.energy), recency(since(c, "lounge"), 60)],
  },
  { // walk to the clock corner, sip a coffee, sit with it
    id: "coffee", weight: 1.1, fx: { rest: 0.25, fun: 0.05 },
    score: (c) => [
      Math.max(urgency(c.needs.rest), 1 - c.energy),
      c.phase === "start" ? 1 : c.phase === "mid" || c.phase === "late" ? 0.7 : lateDay(c.phase) ? 0.15 : 0.4,
      recency(since(c, "coffee"), 30 * 60),
    ],
  },
  { // curl up with a book in his spot (or on top of a window, in chill mode)
    id: "read", weight: 1, fx: { fun: 0.15, curiosity: 0.2, rest: 0.15 },
    score: (c) => [
      Math.max(urgency(c.needs.curiosity), urgency(c.needs.fun) * 0.8),
      c.app === "office" || c.app === "mail" ? 1 : 0.7,
      recency(since(c, "read"), 8 * 60),
    ],
  },
  { // juggle, yo-yo, doodle, a magic trick: fun, but tiring
    id: "play", weight: 1.2, fx: { fun: 0.35, rest: -0.25 },
    score: (c) => [
      urgency(c.needs.fun),
      ramp(c.needs.rest, 0.15, 0.5),
      0.5 + 0.5 * c.energy,
      0.6 + 0.4 * Math.max(0, c.valence),
      calmFactor(c, 0.5),
      recency(since(c, "play"), 4 * 60),
    ],
  },
  { // wander off to see what's at the other end of the screen (or the other screen, or up a window)
    id: "explore", weight: 1, fx: { curiosity: 0.4, rest: -0.2 },
    score: (c) => [
      c.roam ? 1 : 0,
      urgency(c.needs.curiosity),
      ramp(c.needs.rest, 0.2, 0.5),
      0.5 + 0.5 * c.energy,
      calmFactor(c, 0.55),
      recency(since(c, "explore"), 6 * 60),
    ],
  },
  { // come over to where you're working and keep you company
    id: "visit", weight: 1, fx: { social: 0.2, curiosity: 0.05, rest: -0.05 },
    score: (c) => [
      c.roam ? 1 : 0,
      urgency(c.needs.social),
      c.app === "video" ? 0 : 1,
      0.5 + 0.5 * c.energy,
      recency(since(c, "visit"), 15 * 60),
    ],
  },
  { // you're coding / writing: he sets up his little laptop next to you
    id: "workAlong", weight: 1.3, fx: { social: 0.12, fun: -0.05 },
    score: (c) => [isWork(c.app) ? 1 : 0, 0.5 + 0.5 * urgency(c.needs.social), recency(since(c, "workAlong"), 8 * 60)],
  },
  { // something's playing: headphones on
    id: "music", weight: 1.6, fx: { fun: 0.2, rest: 0.1 },
    score: (c) => [c.music ? 1 : 0, 0.5 + 0.5 * urgency(c.needs.fun), recency(since(c, "music"), 2 * 60)],
  },
  { // nod off for a minute; wake with a start
    id: "nap", weight: 1, fx: { rest: 0.7 },
    score: (c) => [
      ramp(1 - c.energy, 0.45, 0.8) * 0.7 + urgency(c.needs.rest) * 0.6,
      c.mode === "chill" || lateDay(c.phase) ? 1 : 0.35,
      recency(since(c, "nap"), 25 * 60),
    ],
  },
  { // been sitting too long: get up, stretch, pace a bit
    id: "stretchLegs", weight: 0.9, fx: { rest: -0.05, curiosity: 0.05 },
    score: (c) => [ramp(c.stillFor, 120, 420), ramp(c.needs.rest, 0.5, 0.85), recency(since(c, "stretchLegs"), 5 * 60)],
  },
  { // little things: look about, turn round, scratch his head, yawn. Keeps pauses between the big ones.
    id: "potter", weight: 0.14, fx: { curiosity: 0.02 },
    score: (c) => [recency(since(c, "potter"), 45)],
  },
];

export interface Scored { id: ActivityId; score: number; }

export function scoreAll(c: LifeCtx, defs = ACTIVITIES): Scored[] {
  return defs.map((d) => ({ id: d.id, score: d.weight * utility(d.score(c)) * (c.urges?.[d.id] ?? 1) })).sort((a, b) => b.score - a.score);
}

/** Weighted pick among the best few (sensible, not predictable). Scores are squared, so the
 *  top choice usually wins but a close second gets its turn. `r` is a uniform 0..1 roll. */
export function choose(scored: Scored[], r = Math.random(), top = 3): ActivityId {
  // far-behind options don't get a ticket: with nothing pressing he takes it easy, instead of
  // doing whatever's left just because the better things were done a minute ago
  const lead = scored[0]?.score ?? 0;
  const best = scored.filter((s) => s.score > 0 && s.score >= lead * 0.4).slice(0, top);
  if (!best.length) return "potter";
  const w = best.map((s) => s.score * s.score);
  let x = r * w.reduce((a, b) => a + b, 0);
  for (let i = 0; i < best.length; i++) { x -= w[i]; if (x <= 0) return best[i].id; }
  return best[best.length - 1].id;
}

export function fxOf(id: ActivityId): Partial<NeedLevels> {
  return ACTIVITIES.find((d) => d.id === id)?.fx ?? {};
}
