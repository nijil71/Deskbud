// Weekly time reports from the activity diary: week totals, a timesheet, the Friday recap,
// and the long-term archive. Pure functions only (unit-tested); storage lives in activity.ts.
import type { DayLog, Thing } from "./activity.ts";

// ------------------------------------------------------------------ dates (local, "YYYY-MM-DD")

const pad = (n: number) => String(n).padStart(2, "0");
export const dayKey = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const at = (day: string) => new Date(day + "T12:00:00"); // noon: safe across DST changes

export function addDays(day: string, n: number) {
  const d = at(day); d.setDate(d.getDate() + n);
  return dayKey(d);
}
/** The Monday that starts this day's week. */
export function weekStart(day: string) {
  const dow = (at(day).getDay() + 6) % 7; // Mon 0 … Sun 6
  return addDays(day, -dow);
}
export const weekDays = (monday: string) => Array.from({ length: 7 }, (_, i) => addDays(monday, i));

// ------------------------------------------------------------------ week totals

export interface WeekSum {
  week: string;                         // the Monday
  days: number;                         // days with at least WORKDAY_SEC at the desk
  active: number; callSec: number; calls: number; focus: number; breaks: number;
  perDay: number[];                     // seconds at the desk, Mon..Sun
  things: Record<string, Thing>;
  apps: Record<string, number>;
  tasks: Record<string, { n: number; s: number }>;
}
/** A day counts as a working day once you've been at the desk this long. */
export const WORKDAY_SEC = 30 * 60;
/** Archived weeks keep only their biggest items, so the history file stays small. */
const ROLLUP_TOP = 25;

export const emptyWeek = (week: string): WeekSum => ({
  week, days: 0, active: 0, callSec: 0, calls: 0, focus: 0, breaks: 0, perDay: [0, 0, 0, 0, 0, 0, 0], things: {}, apps: {}, tasks: {},
});

/** Add one day into its week's totals (mutates and returns `w`). */
export function addDay(w: WeekSum, d: DayLog): WeekSum {
  const i = Math.round((at(d.day).getTime() - at(w.week).getTime()) / 86_400_000);
  if (i < 0 || i > 6) return w;
  w.perDay[i] += d.active;
  if (d.active >= WORKDAY_SEC) w.days++;
  w.active += d.active; w.callSec += d.callSec; w.calls += d.calls; w.focus += d.focus; w.breaks += d.breaks;
  for (const [k, t] of Object.entries(d.things)) {
    const x = (w.things[k] ??= { s: 0, app: t.app, kind: t.kind });
    x.s += t.s;
  }
  for (const [k, s] of Object.entries(d.apps)) w.apps[k] = (w.apps[k] ?? 0) + s;
  for (const [k, v] of Object.entries(d.tasks ?? {})) {
    const x = (w.tasks[k] ??= { n: 0, s: 0 });
    x.n += v.n; x.s += v.s;
  }
  return w;
}

const top = <T>(r: Record<string, T>, val: (v: T) => number, n: number) =>
  Object.fromEntries(Object.entries(r).sort((a, b) => val(b[1]) - val(a[1])).slice(0, n));

function trimWeek(w: WeekSum): WeekSum {
  w.things = top(w.things, (t) => t.s, ROLLUP_TOP);
  w.apps = top(w.apps, (s) => s, ROLLUP_TOP);
  w.tasks = top(w.tasks, (t) => t.s, ROLLUP_TOP);
  return w;
}

function mergeWeeks(a: WeekSum, b: WeekSum): WeekSum {
  const w = structuredClone(a);
  w.days += b.days; w.active += b.active; w.callSec += b.callSec; w.calls += b.calls; w.focus += b.focus; w.breaks += b.breaks;
  b.perDay.forEach((s, i) => (w.perDay[i] += s));
  for (const [k, t] of Object.entries(b.things)) { const x = (w.things[k] ??= { s: 0, app: t.app, kind: t.kind }); x.s += t.s; }
  for (const [k, s] of Object.entries(b.apps)) w.apps[k] = (w.apps[k] ?? 0) + s;
  for (const [k, v] of Object.entries(b.tasks)) { const x = (w.tasks[k] ??= { n: 0, s: 0 }); x.n += v.n; x.s += v.s; }
  return w;
}

/** A week's totals: its archived rollup (days past 90) plus whatever daily logs remain. */
export function summarizeWeek(monday: string, days: Record<string, DayLog>, rollup?: WeekSum): WeekSum {
  const w = emptyWeek(monday);
  for (const k of weekDays(monday)) if (days[k]) addDay(w, days[k]);
  return rollup ? mergeWeeks(rollup, w) : w;
}

/** Every week that has anything in it, newest first (always includes the week of `todayKey`). */
export function weeksWithData(days: Record<string, DayLog>, weeks: Record<string, WeekSum>, todayKey: string) {
  const s = new Set<string>([weekStart(todayKey), ...Object.keys(weeks)]);
  for (const [k, d] of Object.entries(days)) if (d.active > 0) s.add(weekStart(k));
  return [...s].sort().reverse();
}

// ------------------------------------------------------------------ timesheet

export interface Timesheet {
  days: string[];                                   // Mon..Sun keys
  rows: { name: string; app: string; perDay: number[]; total: number }[];
  other: number[];                                  // at the desk but not on a named item
  totals: number[];                                 // at the desk, per day
}

/** Named items (≥ minSec over the week) by day; "other" makes each column add up to time at the desk. */
export function timesheet(monday: string, days: Record<string, DayLog>, maxRows = 12, minSec = 15 * 60): Timesheet {
  const keys = weekDays(monday);
  const logs = keys.map((k) => days[k]);
  const sums: Record<string, { app: string; perDay: number[] }> = {};
  logs.forEach((d, i) => {
    if (!d) return;
    for (const [name, t] of Object.entries(d.things)) (sums[name] ??= { app: t.app, perDay: [0, 0, 0, 0, 0, 0, 0] }).perDay[i] += t.s;
  });
  const rows = Object.entries(sums)
    .map(([name, v]) => ({ name, app: v.app, perDay: v.perDay, total: v.perDay.reduce((a, b) => a + b, 0) }))
    .filter((r) => r.total >= minSec).sort((a, b) => b.total - a.total).slice(0, maxRows);
  const totals = logs.map((d) => d?.active ?? 0);
  const other = totals.map((t, i) => Math.max(0, t - rows.reduce((n, r) => n + r.perDay[i], 0)));
  return { days: keys, rows, other, totals };
}

/** Hours with one decimal, the way timesheets want them; blank for nothing. */
export const hrs = (sec: number) => (sec < 180 ? "" : (sec / 3600).toFixed(1));
const dayHead = (k: string) => at(k).toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short" });
const csvCell = (s: string) => (/[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s);
const mdCell = (s: string) => s.replace(/\|/g, "\\|");

export function timesheetCsv(t: Timesheet) {
  const sum = (a: number[]) => a.reduce((x, y) => x + y, 0);
  const lines = [["Item", "App", ...t.days, "Total"].map(csvCell).join(",")];
  for (const r of t.rows) lines.push([r.name, r.app, ...r.perDay.map(hrs), hrs(r.total)].map(csvCell).join(","));
  if (sum(t.other) >= 180) lines.push(["Other", "", ...t.other.map(hrs), hrs(sum(t.other))].map(csvCell).join(","));
  lines.push(["At the desk", "", ...t.totals.map(hrs), hrs(sum(t.totals))].map(csvCell).join(","));
  return lines.join("\r\n") + "\r\n";
}

export function timesheetMarkdown(t: Timesheet) {
  const sum = (a: number[]) => a.reduce((x, y) => x + y, 0);
  // drop days with nothing logged (usually the weekend) so the table fits in a chat message
  const cols = t.days.map((_, i) => i).filter((i) => t.totals[i] >= 180);
  const row = (cells: string[]) => `| ${cells.join(" | ")} |`;
  const lines = [
    row(["Item", ...cols.map((i) => dayHead(t.days[i])), "Total"]),
    row(["---", ...cols.map(() => "---:"), "---:"]),
    ...t.rows.map((r) => row([mdCell(r.name), ...cols.map((i) => hrs(r.perDay[i])), hrs(r.total)])),
  ];
  if (sum(t.other) >= 180) lines.push(row(["Other", ...cols.map((i) => hrs(t.other[i])), hrs(sum(t.other))]));
  lines.push(row(["**At the desk**", ...cols.map((i) => `**${hrs(t.totals[i])}**`), `**${hrs(sum(t.totals))}**`]));
  return lines.join("\n");
}

// ------------------------------------------------------------------ the end-of-week recap

/** Weekday (0 = Sun … 6 = Sat) of the last working day of your week; Friday if none are set. */
export function lastWorkday(days: boolean[]) {
  // the working day with the longest break after it: Friday, or Thursday where the week starts on Sunday
  let best = 5, off = 0;
  for (const d of [0, 6, 5, 4, 3, 2, 1]) {
    if (!days[d]) continue;
    let n = 1;
    while (n < 7 && !days[(d + n) % 7]) n++;
    if (n > off) { off = n; best = d; }
  }
  return best;
}

const short = (sec: number) => { const h = sec / 3600; return h >= 10 ? `${Math.round(h)}h` : h >= 1 ? `${h.toFixed(1).replace(/\.0$/, "")}h` : `${Math.round(sec / 60)}m`; };

/** One bubble line about the week; null when there's too little to say anything. */
export function weekRecap(w: WeekSum, prev?: WeekSum): string | null {
  if (w.active < 4 * 3600) return null;
  const parts = [`This week: ${short(w.active)} at the desk`];
  const best = Object.entries(w.things).sort((a, b) => b[1].s - a[1].s)[0];
  if (best && best[1].s >= 3600) parts[0] += `, mostly ${best[0]}`;
  const extra: string[] = [];
  if (w.focus) extra.push(`${w.focus} focus round${w.focus > 1 ? "s" : ""}`);
  if (w.callSec >= 3600) extra.push(`${short(w.callSec)} in calls`);
  let line = parts[0] + "." + (extra.length ? ` ${extra.join(", ").replace(/^./, (c) => c.toUpperCase())}.` : "");
  if (prev && prev.active >= 4 * 3600) {
    const d = (w.active - prev.active) / prev.active;
    if (d <= -0.15) line += " Lighter than last week 🌿";
    else if (d >= 0.15) line += " Busier than last week 💪";
  }
  return line;
}

// ------------------------------------------------------------------ the archive (history.json)

export interface History { days: Record<string, DayLog>; weeks: Record<string, WeekSum> }
/** Full daily detail is kept this long; older days are folded into their week's totals. */
export const KEEP_DAYS = 90;

/** Move `dropped` days into the archive and fold anything older than KEEP_DAYS into weekly totals. */
export function archive(h: History, dropped: DayLog[], todayKey: string, keepDays = KEEP_DAYS): History {
  for (const d of dropped) h.days[d.day] = d;
  const cutoff = addDays(todayKey, -keepDays);
  for (const k of Object.keys(h.days).filter((k) => k < cutoff).sort()) {
    const wk = weekStart(k);
    h.weeks[wk] = trimWeek(addDay(h.weeks[wk] ?? emptyWeek(wk), h.days[k]));
    delete h.days[k];
  }
  return h;
}
