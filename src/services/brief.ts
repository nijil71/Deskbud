// The start-of-day brief, the pure part: what's ahead in the rest of your shift, in one bubble.
// Meetings (from the calendar: classic Outlook, or the ICS link the new Outlook publishes), the
// longest free stretch, GitHub things waiting for you, repos with work only on this PC, the weather,
// and a fun fact to start on (services/funfact.ts).
// No imports, so tests can run it (tests/brief.test.ts). brain.ts decides when, and wires the clicks.

export interface BriefMeeting { title: string; at: number; end: number; url: string }

/** The GitHub to-do list, counted (github.ts ghTodo, by its note). */
export interface BriefGh { fail: number; changes: number; ready: number; reviews: number }

export interface BriefIn {
  now: number;
  /** when your shift ends today (epoch ms): meetings after it belong to another day */
  shiftEnd: number;
  /** "ok": a calendar answered · "none": nothing connected · "new": only the new Outlook, which can't be
   *  read yet (no COM): no meetings row at all */
  calendar: "ok" | "none" | "new";
  /** calendar + hand-added meetings, any order (all-day and "free" ones already left out) */
  meetings: BriefMeeting[];
  /** null: GitHub alerts are off or haven't looked yet */
  gh: BriefGh | null;
  /** repos with uncommitted or unpushed work */
  loose: number;
  /** weatherText() without its emoji, or "" */
  weather: string;
  /** the line icon for it: rain, snow, storm, sun or cloud */
  weatherIcon?: string;
  /** today's fun fact (funfact.ts), or null when it's off or wouldn't load */
  fact?: { text: string; url: string } | null;
}

export type BriefAct = "calendar" | "join" | "github" | "loose" | "fact" | "city";

export interface BriefRow { icon: string; text: string; note?: string; act?: BriefAct }

/** Busy time merged into blocks, so overlapping meetings count once. */
export function busyBlocks(ms: BriefMeeting[], from: number, to: number): [number, number][] {
  const out: [number, number][] = [];
  for (const m of [...ms].sort((a, b) => a.at - b.at)) {
    const s = Math.max(m.at, from), e = Math.min(m.end, to);
    if (e <= s) continue;
    const last = out[out.length - 1];
    if (last && s <= last[1]) last[1] = Math.max(last[1], e);
    else out.push([s, e]);
  }
  return out;
}

/** The longest gap between meetings from `from` to `to`, if it's at least `min` ms. */
export function freeStretch(ms: BriefMeeting[], from: number, to: number, min = 45 * 60_000): { from: number; to: number } | null {
  let best: { from: number; to: number } | null = null, t = from;
  for (const [s, e] of [...busyBlocks(ms, from, to), [to, to] as [number, number]]) {
    if (s - t >= min && (!best || s - t > best.to - best.from)) best = { from: t, to: s };
    t = Math.max(t, e);
  }
  return best;
}

/** "45 min", "2 h", "2 h 30" */
export function span(ms: number) {
  const m = Math.round(ms / 60_000);
  return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60}` : ""}`;
}

const short = (t: string, n = 28) => (t.length > n ? t.slice(0, n - 1) + "…" : t);

/**
 * The brief's rows, most useful first. `clock` formats a time (the app passes the locale's; tests a fixed one).
 * Text is plain: the caller escapes it.
 */
export function buildBrief(i: BriefIn, clock: (ms: number) => string): BriefRow[] {
  const rows: BriefRow[] = [];
  const ahead = i.meetings.filter((m) => m.end > i.now && m.at < i.shiftEnd).sort((a, b) => a.at - b.at);

  if (i.calendar !== "ok" && !ahead.length) {
    if (i.calendar === "none") rows.push({ icon: "calendar", text: "Connect your calendar", note: "Then I can list today's meetings here", act: "calendar" });
  } else if (!ahead.length) {
    rows.push({ icon: "calendar", text: "No meetings for the rest of the day", note: "A clear run for deep work" });
  } else {
    const first = ahead[0], live = first.at <= i.now;
    const inCalls = busyBlocks(ahead, i.now, i.shiftEnd).reduce((t, [s, e]) => t + e - s, 0);
    const soon = !live && first.at - i.now <= 15 * 60_000;
    rows.push({
      icon: "calendar",
      text: `${ahead.length} meeting${ahead.length > 1 ? "s" : ""} · ${span(inCalls)} in calls`,
      note: ahead.slice(0, 3).map((m) => `${m.at <= i.now ? "now" : clock(m.at)} ${short(m.title)}`).join(" · ") + (ahead.length > 3 ? ` · +${ahead.length - 3}` : ""),
      // starting soon (or already on) with a link: one click to join
      act: (live || soon) && first.url ? "join" : undefined,
    });
    const free = freeStretch(ahead, i.now, i.shiftEnd);
    if (free) rows.push({ icon: "clock", text: `Longest free stretch ${clock(free.from)}–${clock(free.to)}`, note: `${span(free.to - free.from)}, good for a focus round` });
  }

  if (i.gh) {
    const g = i.gh, parts: string[] = [];
    if (g.fail) parts.push(`${g.fail} failing check${g.fail > 1 ? "s" : ""}`);
    if (g.changes) parts.push(`${g.changes} with changes asked`);
    if (g.reviews) parts.push(`${g.reviews} review${g.reviews > 1 ? "s" : ""} for you`);
    if (g.ready) parts.push(`${g.ready} ready to merge`);
    const n = g.fail + g.changes + g.reviews + g.ready;
    if (n) rows.push({ icon: g.fail ? "alert" : "branch", text: `${n} thing${n > 1 ? "s" : ""} on GitHub`, note: parts.join(" · "), act: "github" });
  }

  if (i.loose) rows.push({ icon: "folder", text: `${i.loose} repo${i.loose > 1 ? "s" : ""} with work only on this PC`, note: "Uncommitted or not pushed yet", act: "loose" });

  if (i.weather) rows.push({ icon: i.weatherIcon || "cloud", text: i.weather });
  // last: something to smile at before you start; click to read the article
  if (i.fact) rows.push({ icon: "bulb", text: i.fact.text, note: "From Wikipedia's Did you know", act: "fact" });
  return rows;
}

/** GitHub's to-do list (ghTodo), counted by kind. */
export function countGh(todo: { note: string }[]): BriefGh {
  const n = (re: RegExp) => todo.filter((t) => re.test(t.note)).length;
  return { fail: n(/checks failing/), changes: n(/changes requested/), ready: n(/ready to merge/), reviews: n(/review for/) };
}
