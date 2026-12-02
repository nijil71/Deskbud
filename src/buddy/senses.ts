// What the buddy notices, and how it changes him. Three things, all cheap:
//  • habituation: the first window dropped on him startles him, the second annoys him, after a
//    few he can't be bothered (like a GTA ped that stops reacting to you circling it). It wears
//    off after a quiet spell.
//  • urges: what he notices nudges what he'll want to do next, for a while (you're stuck → he
//    wants to come and sit with you; you're in deep focus → he keeps the showy stuff down).
//    They multiply the daily-life scores in life.ts.
//  • a short log of what happened today, for the lines and memories that come later.
// Pure logic, no DOM or Tauri: tests/senses.test.ts runs it.
import type { ActivityId } from "./life";

export type Stim =
  | "covered"       // a window dragged on top of him
  | "tossed"        // thrown / dropped hard
  | "stuck"         // you're stuck: lots of deleting, hopping to help sites (state.ts)
  | "unstuck"       // …and you've got going again
  | "deep"          // you're in deep focus
  | "switchStorm"   // flicking between apps fast
  | "flick"         // the cursor whizzed past his head
  | "musicStopped"  // the song stopped while he was enjoying it
  | "cpu" | "mem" | "battery" | "clipboard" | "pet" | "back";

export type Response = "fresh" | "again" | "fedUp" | "ignore";

/** How long one of each counts towards getting used to it (ms). */
const WINDOW: Partial<Record<Stim, number>> = {
  covered: 10 * 60_000, tossed: 3 * 60_000, flick: 2 * 60_000, switchStorm: 15 * 60_000,
  stuck: 60 * 60_000, unstuck: 60 * 60_000, musicStopped: 10 * 60_000,
};
const DEFAULT_WINDOW = 10 * 60_000;

export interface Felt { type: Stim; at: number; r: Response; }

export class Senses {
  /** today's notable moments, newest last (capped) */
  log: Felt[] = [];
  private urgeList: { id: ActivityId; k: number; until: number; ms: number }[] = [];
  /** every moment noticed, for the long-term diary (diary.ts) */
  onFeel?: (type: Stim, now: number) => void;

  /** Notice something. Returns how strongly to react, given how often it's happened lately. */
  feel(type: Stim, now = Date.now()): Response {
    const win = WINDOW[type] ?? DEFAULT_WINDOW;
    const n = this.log.filter((e) => e.type === type && now - e.at < win).length + 1;
    const r: Response = n === 1 ? "fresh" : n === 2 ? "again" : n <= 4 ? "fedUp" : "ignore";
    this.log.push({ type, at: now, r });
    if (this.log.length > 200) this.log.splice(0, this.log.length - 200);
    this.onFeel?.(type, now);
    return r;
  }

  /** How many of `type` in the last `ms`. */
  count(type: Stim, ms: number, now = Date.now()) {
    return this.log.filter((e) => e.type === type && now - e.at < ms).length;
  }

  /** Make an activity more (k > 1) or less (k < 1) appealing for `ms`. A newer urge for the same
   *  activity replaces the old one. */
  urge(id: ActivityId, k: number, ms: number, now = Date.now()) {
    this.urgeList = this.urgeList.filter((u) => u.id !== id && u.until > now);
    this.urgeList.push({ id, k, until: now + ms, ms });
  }

  /** Current multipliers. They fade out over their last third instead of stopping dead. */
  urges(now = Date.now()): Partial<Record<ActivityId, number>> {
    this.urgeList = this.urgeList.filter((u) => u.until > now);
    const out: Partial<Record<ActivityId, number>> = {};
    for (const u of this.urgeList) {
      const fade = Math.min(1, (u.until - now) / (u.ms / 3));
      out[u.id] = 1 + (u.k - 1) * fade;
    }
    return out;
  }
}

/** Fast app switching: `n` switches within `ms`. */
export class SwitchWatch {
  private t: number[] = [];
  private n: number;
  private ms: number;
  constructor(n = 8, ms = 20_000) { this.n = n; this.ms = ms; }
  /** Count a switch; true the moment it becomes a storm (once per storm). */
  add(now = Date.now()): boolean {
    this.t = this.t.filter((x) => now - x < this.ms);
    this.t.push(now);
    if (this.t.length === this.n) return true;
    return false;
  }
}

export interface Pt { x: number; y: number; t: number; }

/** Did the cursor just whizz past his head? Two samples in screen px; `head` is his head's centre,
 *  `s` his scale. Fast (≥ 2600 px/s at 100 % scale) and passing within ~140 px. */
export function isFlick(a: Pt, b: Pt, head: { x: number; y: number }, s: number): boolean {
  const dt = (b.t - a.t) / 1000;
  if (dt <= 0 || dt > 0.25) return false;
  const dx = b.x - a.x, dy = b.y - a.y, len = Math.hypot(dx, dy);
  if (len / dt < 2600 * s) return false;
  // closest point of the segment to his head
  const k = Math.max(0, Math.min(1, ((head.x - a.x) * dx + (head.y - a.y) * dy) / (len * len)));
  const d = Math.hypot(a.x + dx * k - head.x, a.y + dy * k - head.y);
  // passing by, not landing on him (that's a click or a pet)
  return d < 140 * s && Math.hypot(b.x - head.x, b.y - head.y) > 60 * s;
}
