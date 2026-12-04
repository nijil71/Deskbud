// Headphone hearing safety, the counting: the WHO's safe-listening guide allows 80 dB for 40 hours
// a week, and half as long for every 3 dB louder. src-tauri/src/hearing.rs measures; this adds up
// a week's share and decides when to say something. Pure, so tests/hearing.test.ts can run it.

/** WHO: 80 dB(A) for 40 h a week; every +3 dB halves the time. */
export const SAFE_DB = 80;
export const SAFE_HOURS = 40;

/** How long a week's allowance lasts at `db` (hours). */
export function hoursAllowed(db: number): number {
  return SAFE_HOURS * 2 ** ((SAFE_DB - db) / 3);
}

/** Share of the week's allowance (0–1+) used by `secs` at an average of `db`. */
export function doseOf(secs: number, db: number): number {
  return secs <= 0 || db <= 0 ? 0 : secs / 3600 / hoursAllowed(db);
}

export interface HearState {
  /** ISO week, "2026-W49": the allowance starts again each Monday */
  week: string;
  /** share of this week's allowance used */
  dose: number;
  /** seconds of headphone sound this week */
  secs: number;
  /** the last warning given, by kind, as its week or day key */
  told: { week?: string; loud?: string };
  /** the last minutes, for "that's loud right now": [secs, level] */
  recent: [number, number][];
}

export const EMPTY: HearState = { week: "", dose: 0, secs: 0, told: {}, recent: [] };

/** "2026-W49" (ISO 8601 week of the local date). */
export function weekKey(d: Date): string {
  const t = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
  const day = t.getUTCDay() || 7;
  t.setUTCDate(t.getUTCDate() + 4 - day);
  const y = t.getUTCFullYear();
  const wk = Math.ceil(((+t - Date.UTC(y, 0, 1)) / 86400_000 + 1) / 7);
  return `${y}-W${String(wk).padStart(2, "0")}`;
}
const dayKey = (d: Date) => `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`;

/** "Loud right now": this average over the last few minutes uses a week's allowance in ~2.5 hours. */
export const LOUD_DB = 92;
const RECENT_SECS = 180;

export type Warn = { kind: "week"; dose: number } | { kind: "loud"; db: number; hours: number };

/** Add what was heard (from hearing_take) and say whether to warn. At most one "loud" a day and
 *  one "week" a week; the week's warning comes when the allowance is used up. */
export function addHeard(st: HearState, secs: number, db: number, now: Date): { st: HearState; warn: Warn | null } {
  const wk = weekKey(now);
  const s: HearState = st.week === wk ? { ...st, told: { ...st.told }, recent: [...st.recent] } : { ...EMPTY, week: wk, told: { ...st.told }, recent: [] };
  if (secs > 0) {
    s.dose += doseOf(secs, db);
    s.secs += secs;
    s.recent.push([secs, db]);
    // keep about the last 3 minutes
    let total = s.recent.reduce((a, [t]) => a + t, 0);
    while (s.recent.length > 1 && total - s.recent[0][0] >= RECENT_SECS) total -= s.recent.shift()![0];
  } else if (s.recent.length) {
    s.recent = []; // a pause: "right now" starts over
  }
  let warn: Warn | null = null;
  const heard = s.recent.reduce((a, [t]) => a + t, 0);
  const avg = heard ? 10 * Math.log10(s.recent.reduce((a, [t, l]) => a + t * 10 ** (l / 10), 0) / heard) : 0;
  if (s.dose >= 1 && s.told.week !== wk) {
    s.told.week = wk;
    warn = { kind: "week", dose: s.dose };
  } else if (heard >= RECENT_SECS * 0.9 && avg >= LOUD_DB && s.told.loud !== dayKey(now)) {
    s.told.loud = dayKey(now);
    warn = { kind: "loud", db: Math.round(avg), hours: hoursAllowed(avg) };
  }
  return { st: s, warn };
}

/** The average level of the last few minutes (dB), and how long that covers (s). */
export function recentLevel(st: HearState): { db: number; secs: number } {
  const secs = st.recent.reduce((a, [t]) => a + t, 0);
  return { secs, db: secs ? 10 * Math.log10(st.recent.reduce((a, [t, l]) => a + t * 10 ** (l / 10), 0) / secs) : 0 };
}

/** "2 h 30 min" / "45 min". */
export function hoursText(h: number): string {
  const m = Math.max(1, Math.round(h * 60));
  return m >= 60 ? `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}` : `${m} min`;
}
