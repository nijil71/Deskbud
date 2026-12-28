// First run, as plain data and pure functions (no DOM, no Tauri) so tests can check it:
//  • the goals the welcome window asks about, and how picking them sets Settings
//  • the "here's what I'll do" summary on its last screen
//  • the three first steps he teaches on the real desktop afterwards (ui/quests.ts)
// The welcome window (src/welcome/) is the only writer of goals; main.ts runs the first steps.
import type { Settings } from "./settings.ts";

export type GoalId = "green" | "care" | "focus" | "calls" | "claude" | "dev";

export interface Goal {
  id: GoalId;
  icon: string;          // shared/icons.ts
  title: string;
  text: string;
  /** what he acts out in the welcome window while this card is hovered or picked */
  act: { name: string; args?: unknown };
}

export const GOALS: Goal[] = [
  { id: "green", icon: "dot", title: "Keep me Available", text: "I nudge the mouse when you step away, so Teams stays green.", act: { name: "holdSign", args: { text: "● Available", dur: 60 } } },
  { id: "care", icon: "droplet", title: "Look after me", text: "Water, eye and stretch breaks, at a pause.", act: { name: "drink" } },
  { id: "focus", icon: "headphones", title: "Help me focus", text: "Focus rounds, and a nudge off YouTube.", act: { name: "focus", args: { dur: 60 } } },
  { id: "calls", icon: "calendar", title: "Calls and meetings", text: "Heads-ups from your Outlook calendar; music pauses for calls.", act: { name: "shh" } },
  { id: "claude", icon: "laptop", title: "Claude Code", text: "Know when Claude is done or needs you.", act: { name: "claudeWork", args: { act: "edit" } } },
  { id: "dev", icon: "plug", title: "GitHub and code", text: "PR alerts, and work you forgot to push.", act: { name: "holdSign", args: { text: "PR ✓", dur: 60 } } },
];

/** A new install, before you've chosen anything: nothing that nudges your mouse, reads your calendar,
 *  interrupts you or starts with Windows is on until you pick it in the welcome. Skipping it keeps this. */
export function untouched(s: Settings): Settings {
  applyGoals(s, new Set());
  s.autostart = false;
  return s;
}

/** Which goals today's settings already amount to: the cards start picked this way, so pressing
 *  Continue without touching anything changes nothing (and "set me up again" shows what you have).
 *  On a new install that's none of them (`untouched`). */
export function goalsFrom(s: Settings, found: { claude: boolean; gh: boolean }): Set<GoalId> {
  const g = new Set<GoalId>();
  if (s.keep.enabled) g.add("green");
  if (s.reminders.water.on || s.reminders.stretch.on || s.reminders.eyes.on) g.add("care");
  if (s.guard.on) g.add("focus");
  if (s.callPause || s.hush.on || s.calendar.outlook) g.add("calls");
  if (found.claude) g.add("claude");
  if (s.github.on || found.gh) g.add("dev");
  return g;
}

/** Switch what each goal controls on or off, but only for the goals you changed from how the cards
 *  started (`from`): a card left alone leaves its features alone. (Without that, leaving the Claude
 *  card unpicked on a PC without Claude Code switched off loose ends, which are on by default.)
 *  Without `from`, every goal is applied. Things no goal is about (his looks, the brief…) never change. */
export function applyGoals(s: Settings, g: Set<GoalId>, from?: Set<GoalId>) {
  const changed = (id: GoalId) => !from || from.has(id) !== g.has(id);
  if (changed("green")) s.keep.enabled = g.has("green");
  if (changed("care")) for (const k of ["water", "stretch", "eyes"] as const) s.reminders[k].on = g.has("care");
  if (changed("focus")) s.guard.on = g.has("focus");
  if (changed("calls")) s.callPause = s.hush.on = s.calendar.outlook = g.has("calls");
  if (changed("claude")) s.claudeShow = g.has("claude");
  if (changed("dev")) s.github.on = g.has("dev");
  // loose ends looks at the folders Claude Code worked in as well as your own list
  if (changed("dev") || changed("claude")) s.looseEnds.on = g.has("dev") || g.has("claude");
}

// ------------------------------------------------------------------ time

const DAY_NAMES = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

export const hhmm = (min: number) => `${String(Math.floor(min / 60) % 24).padStart(2, "0")}:${String(min % 60).padStart(2, "0")}`;

/** "Mon–Fri", "Mon, Wed, Fri", "Every day", "Sat–Sun"… (runs of 3+ days are joined with a dash) */
export function daysLabel(days: boolean[]): string {
  const on = days.map((d, i) => (d ? i : -1)).filter((i) => i >= 0);
  if (on.length === 7) return "Every day";
  if (!on.length) return "No days";
  // Monday first, the way a work week reads
  const order = [1, 2, 3, 4, 5, 6, 0].filter((i) => days[i]);
  const runs: number[][] = [];
  for (const d of order) {
    const last = runs[runs.length - 1];
    const prev = last?.[last.length - 1];
    if (last && prev !== undefined && (prev + 1) % 7 === d && !(prev === 0)) last.push(d);
    else runs.push([d]);
  }
  return runs.map((r) => (r.length >= 3 ? `${DAY_NAMES[r[0]]}–${DAY_NAMES[r[r.length - 1]]}` : r.map((d) => DAY_NAMES[d]).join(", "))).join(", ");
}

/** The shift's length in hours, for "9 h": wraps past midnight (22:00–06:00 is 8 h). */
export function shiftHours(start: number, end: number) {
  const m = ((end - start + 1440) % 1440) || 1440;
  return Math.round(m / 6) / 10;
}

// ------------------------------------------------------------------ the summary

export interface Connected { claude: boolean; gh: boolean; outlook: boolean; autostart: boolean }

/** One line each for what he'll do, in the order of a day, for the welcome window's last screen. */
export function summary(s: Settings, g: Set<GoalId>, c: Connected): { icon: string; text: string }[] {
  const hours = `${daysLabel(s.keep.days)}, ${hhmm(s.keep.startMin)}–${hhmm(s.keep.endMin)}`;
  const out: { icon: string; text: string }[] = [];
  if (s.brief) out.push({ icon: "sun", text: `A short brief when your day starts (${hours})` });
  if (g.has("green")) out.push({ icon: "dot", text: "Keep Teams green when you step away, in those hours" });
  if (g.has("care")) {
    const r = s.reminders, parts = [r.water.on && `water every ${r.water.every} min`, r.eyes.on && `eyes every ${r.eyes.every}`, r.stretch.on && `stretch every ${r.stretch.every}`].filter(Boolean);
    out.push({ icon: "droplet", text: `Breaks: ${parts.join(", ")}` });
  }
  if (g.has("focus")) out.push({ icon: "headphones", text: "Focus rounds from my menu, and a nudge if you drift" });
  if (g.has("calls")) out.push({ icon: "calendar", text: c.outlook ? "Meeting heads-ups from Outlook, and music paused for calls" : "Music paused for calls; add meetings from my menu" });
  if (g.has("claude")) out.push({ icon: "laptop", text: c.claude ? "Tell you when Claude Code finishes or needs you" : "Claude Code: connect it any time in Settings → Developers" });
  if (g.has("dev")) out.push({ icon: "plug", text: c.gh ? "GitHub alerts, and repos you forgot to push" : "Repos you forgot to push; GitHub alerts once you sign in" });
  out.push({ icon: "turn", text: c.autostart ? "Start with Windows, so I'm here every morning" : "Wait for you to start me (no autostart)" });
  return out;
}

// ------------------------------------------------------------------ first steps on the desktop

export type StepId = "menu" | "drop" | "pet";

export const FIRST_STEPS: { id: StepId; title: string; how: string; done: string }[] = [
  { id: "menu", title: "Right-click me", how: "Everything I do is in that menu.", done: "That's my menu. Focus, notes, snips and Settings all live there." },
  { id: "drop", title: "Drop a file on me", how: "Any file from Explorer or your desktop.", done: "Nice catch! I convert, hold and Recycle files, and say who's locking one." },
  { id: "pet", title: "Rub my head", how: "Move the pointer back and forth over my hair.", done: "Hehe. That's how you say thanks 💛" },
];

export interface FirstSteps { done: string[]; off: boolean; since: number }

/** Show the first steps? Not once they're all done, hidden, or a week has gone by. */
export function stepsActive(f: FirstSteps, now: number) {
  return !f.off && f.since > 0 && now - f.since < 7 * 86_400_000 && FIRST_STEPS.some((x) => !f.done.includes(x.id));
}

/** Mark one done. Returns the new state and whether it was news (so he reacts once). */
export function markStep(f: FirstSteps, id: StepId): { f: FirstSteps; fresh: boolean; all: boolean } {
  if (f.done.includes(id)) return { f, fresh: false, all: FIRST_STEPS.every((x) => f.done.includes(x.id)) };
  const done = [...f.done, id];
  return { f: { ...f, done }, fresh: true, all: FIRST_STEPS.every((x) => done.includes(x.id)) };
}
