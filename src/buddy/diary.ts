// His memory of your days together: one small record per day (when you were around, a few counts,
// the songs), kept for 60 days in deskbud.json and never sent anywhere. Each day he looks back
// over it and notices patterns ("late three nights this week", "you're in early today", "this
// song again"), the reflection step of Stanford's Generative Agents, done with plain counting
// instead of a language model. Those become facts his lines can be tagged with (lines.data.ts).
// Pure logic, no DOM or Tauri: tests/diary.test.ts runs it.
import type { Facts } from "./lines";

export interface DayRec {
  /** local date, YYYY-MM-DD */
  d: string;
  dow: number;
  /** first and last minute of the day you were at the PC (minutes after midnight) */
  first: number;
  last: number;
  /** counts, by senses.ts names: pet, tossed, covered, stuck, deep, switchStorm, … */
  n: Record<string, number>;
  /** song title → plays */
  songs: Record<string, number>;
}

export interface DiarySave { days: DayRec[]; }

export const KEEP_DAYS = 60;

export const dateKey = (t: number) => {
  const d = new Date(t);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};
const minuteOf = (t: number) => { const d = new Date(t); return d.getHours() * 60 + d.getMinutes(); };
const daysBetween = (a: string, b: string) => Math.round((Date.parse(b + "T12:00:00") - Date.parse(a + "T12:00:00")) / 86_400_000);

export class Diary {
  days: DayRec[];
  constructor(saved?: DiarySave | null) {
    this.days = Array.isArray(saved?.days) ? saved!.days.filter((x) => x && typeof x.d === "string").slice(-KEEP_DAYS) : [];
  }
  save(): DiarySave { return { days: this.days }; }

  /** follows Settings → My day → Activity diary: paused, he notes nothing new */
  on = true;

  /** Forget one day (YYYY-MM-DD) or everything, with the activity diary. */
  forget(day?: string) {
    // in place either way: memory keeps pointing at this array
    for (let i = this.days.length - 1; i >= 0; i--) if (!day || this.days[i].d === day) this.days.splice(i, 1);
  }

  /** Today's record (made on first use). */
  today(now = Date.now()): DayRec {
    const d = dateKey(now);
    const last = this.days[this.days.length - 1];
    if (last?.d === d) return last;
    // the clock went back (time zone, a correction): that day's record already exists
    const had = this.days.find((x) => x.d === d);
    if (had) return had;
    const m = minuteOf(now);
    const r: DayRec = { d, dow: new Date(now).getDay(), first: m, last: m, n: {}, songs: {} };
    this.days.push(r);
    this.days.sort((a, b) => (a.d < b.d ? -1 : a.d > b.d ? 1 : 0)); // in place: memory keeps pointing at it
    if (this.days.length > KEEP_DAYS) this.days.splice(0, this.days.length - KEEP_DAYS);
    return r;
  }

  /** You're at the PC right now. */
  seen(now = Date.now()) {
    if (!this.on) return;
    const r = this.today(now), m = minuteOf(now);
    r.first = Math.min(r.first, m);
    r.last = Math.max(r.last, m);
  }

  note(kind: string, now = Date.now(), k = 1) {
    if (!this.on) return;
    const r = this.today(now);
    r.n[kind] = (r.n[kind] ?? 0) + k;
  }

  song(title: string, now = Date.now()) {
    if (!title || !this.on) return;
    const r = this.today(now), t = title.slice(0, 80);
    r.songs[t] = (r.songs[t] ?? 0) + 1;
    const keys = Object.keys(r.songs);
    if (keys.length > 12) { // keep the day's most played (never the one playing now: it'd never get in)
      keys.filter((k) => k !== t).sort((a, b) => r.songs[a] - r.songs[b]).slice(0, keys.length - 12).forEach((k) => delete r.songs[k]);
    }
  }
}

/** Your working hours, minutes after midnight (as in Settings). */
export interface Hours { start: number; end: number; }

const median = (xs: number[]) => {
  if (!xs.length) return NaN;
  const s = [...xs].sort((a, b) => a - b), i = s.length >> 1;
  return s.length % 2 ? s[i] : (s[i - 1] + s[i]) / 2;
};
const topSong = (r: DayRec) => Object.entries(r.songs).sort((a, b) => b[1] - a[1])[0]?.[0] ?? "";

/** Looking back: patterns over the last days, as facts for his lines. Only past days with you
 *  around count, and days before today never change, so this is cheap enough to run per line. */
export function recall(days: DayRec[], now: number, hours: Hours): Facts {
  const todayKey = dateKey(now);
  const today = days.find((r) => r.d === todayKey);
  const past = days.filter((r) => r.d !== todayKey);
  const ago = (r: DayRec) => daysBetween(r.d, todayKey);
  const week = days.filter((r) => ago(r) < 7);              // the last 7 days, today included
  const lastWeek = days.filter((r) => ago(r) >= 7 && ago(r) < 14);
  const overnight = hours.end <= hours.start;
  const lateDay = (r: DayRec) => !overnight && r.last > hours.end + 60;
  const yesterday = past.find((r) => ago(r) === 1);

  // days in a row with you (today counts once it's started)
  let streak = 0;
  for (let i = days.length - 1, want = 0; i >= 0; i--) {
    const a = ago(days[i]);
    if (a === want) { streak++; want++; } else if (a > want) break;
  }

  // when you usually start on a weekday (median of the last 10 working days)
  const starts = past.filter((r) => r.dow >= 1 && r.dow <= 5).slice(-10).map((r) => r.first);
  const usual = starts.length >= 4 ? median(starts) : NaN;
  const startDiff = today && Number.isFinite(usual) ? Math.round(today.first - usual) : null;

  // a song you've played on 3+ different days this week
  const songDays: Record<string, number> = {};
  for (const r of week) for (const s of Object.keys(r.songs)) songDays[s] = (songDays[s] ?? 0) + 1;
  const fav = Object.entries(songDays).filter(([, n]) => n >= 3).sort((a, b) => b[1] - a[1])[0]?.[0] ?? "";

  const sum = (rs: DayRec[], k: string) => rs.reduce((a, r) => a + (r.n[k] ?? 0), 0);
  const daysWith = (rs: DayRec[], k: string) => rs.filter((r) => (r.n[k] ?? 0) > 0).length;

  return {
    streak,
    startDiff,                                  // minutes: negative = earlier than usual
    lateWeek: week.filter(lateDay).length,      // late finishes in the last 7 days
    lateLastWeek: lastWeek.filter(lateDay).length,
    yLate: yesterday ? lateDay(yesterday) : false,
    yPets: yesterday?.n.pet ?? 0,
    yStuck: yesterday?.n.stuck ?? 0,
    stuckWeek: sum(week, "stuck"),
    deepWeek: daysWith(week, "deep"),           // days with deep focus this week
    petsWeek: sum(week, "pet"),
    favSong: fav,
    yTopSong: yesterday ? topSong(yesterday) : "",
    gapDays: past.length ? ago(past[past.length - 1]) : 0, // days since the last day together before today
    known: days.length,                         // how many days he has to go on
  };
}

/** What he's learned you like: activities you tend to pet him during become favourites
 *  (up to ×1.5 after a dozen pets), so over weeks each buddy grows a little different. */
export function fondness(likes: Record<string, number>): Record<string, number> {
  const out: Record<string, number> = {};
  for (const [id, n] of Object.entries(likes)) out[id] = 1 + 0.5 * Math.min(1, n / 12);
  return out;
}
