// What he says, chosen the way Valve's Left 4 Dead picks dialogue (Elan Ruskin, GDC 2012): every
// line is tagged with the facts it needs ("third coffee today", "Friday", "you're stuck"), and of
// the lines whose tags all hold right now, the most specific wins. A generic line is only the
// fallback, so the more the world says about the moment, the more fitting the line.
// Lines are written ahead of time (lines.data.ts): no model runs on your PC.
// Pure logic, no DOM or Tauri: tests/lines.test.ts runs it.

export type Fact = number | string | boolean | null | undefined;
export type Facts = Record<string, Fact>;

/** A condition on one fact: an exact value, a range, a set, or "anything but". */
export type Crit = Fact | { gt?: number; gte?: number; lt?: number; lte?: number; in?: Fact[]; not?: Fact };

export interface Line {
  /** concept: the moment it's for ("coffee", "visit", "muse", …) */
  c: string;
  /** the text; {name}, {coffees}… are filled from the facts */
  t: string;
  when?: Record<string, Crit>;
  /** relative chance among equally specific lines (default 1) */
  w?: number;
  /** at most once a day / ever */
  once?: "day" | "ever";
  /** say it as a thought bubble */
  thought?: boolean;
}

const DAY = 86_400_000;
/** A line isn't repeated within this long, while something else fits… */
export const REPEAT_MS = 2 * DAY;
/** …and when nothing else does, the longest-unsaid line may come back after this. Sooner than
 *  that he'd rather stay quiet. */
export const MIN_REPEAT_MS = 8 * 3_600_000;

function test1(v: Fact, c: Crit): boolean {
  if (c === null || typeof c !== "object") return v === c;
  if (c.in && !c.in.includes(v)) return false;
  if ("not" in c && v === c.not) return false;
  const n = typeof v === "number" ? v : NaN;
  if (c.gt !== undefined && !(n > c.gt)) return false;
  if (c.gte !== undefined && !(n >= c.gte)) return false;
  if (c.lt !== undefined && !(n < c.lt)) return false;
  if (c.lte !== undefined && !(n <= c.lte)) return false;
  return true;
}

export function matches(line: Line, f: Facts): boolean {
  for (const [k, c] of Object.entries(line.when ?? {})) if (!test1(f[k], c)) return false;
  // a line that names something ({name}, {song}) needs that fact to exist
  for (const m of line.t.matchAll(/\{(\w+)\}/g)) if (f[m[1]] === undefined || f[m[1]] === null || f[m[1]] === "") return false;
  return true;
}

export const specificity = (line: Line) => Object.keys(line.when ?? {}).length;

/** Fill {fact} placeholders. */
export const fill = (t: string, f: Facts) => t.replace(/\{(\w+)\}/g, (_, k) => String(f[k] ?? ""));

const dayOf = (t: number) => { const d = new Date(t); return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`; };

export class Lines {
  /** text → when it was last said (persisted, so restarts don't repeat themselves) */
  used: Record<string, number>;
  db: Line[];
  constructor(db: Line[], used?: Record<string, number> | null) { this.db = db; this.used = { ...(used ?? {}) }; }

  private fresh(l: Line, now: number) {
    const at = this.used[l.t];
    if (at === undefined) return true;
    if (l.once === "ever") return false;
    if (l.once === "day" && dayOf(at) === dayOf(now)) return false;
    return now - at >= REPEAT_MS;
  }

  /** The best line for this moment, or null (nothing fits that hasn't been said lately). */
  pick(concept: string, f: Facts, now = Date.now(), r = Math.random()): { line: Line; text: string } | null {
    const fits = this.db.filter((l) => l.c === concept && matches(l, f));
    const ok = fits.filter((l) => this.fresh(l, now));
    if (!ok.length) {
      // all said lately: the one said longest ago, if it's been a while (never a once-line)
      const old = fits.filter((l) => !l.once && now - (this.used[l.t] ?? 0) >= MIN_REPEAT_MS)
        .sort((a, b) => (this.used[a.t] ?? 0) - (this.used[b.t] ?? 0))[0];
      return old ? { line: old, text: fill(old.t, f) } : null;
    }
    const best = Math.max(...ok.map(specificity));
    const pool = ok.filter((l) => specificity(l) === best);
    let x = r * pool.reduce((a, l) => a + (l.w ?? 1), 0);
    let line = pool[pool.length - 1];
    for (const l of pool) { x -= l.w ?? 1; if (x <= 0) { line = l; break; } }
    return { line, text: fill(line.t, f) };
  }

  /** It was said: don't repeat it for a while. Keeps the record small. */
  mark(line: Line, now = Date.now()) {
    this.used[line.t] = now;
    const keys = Object.keys(this.used);
    if (keys.length > 400) {
      for (const k of keys.sort((a, b) => this.used[a] - this.used[b]).slice(0, keys.length - 400)) delete this.used[k];
    }
  }
}
