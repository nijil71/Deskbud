import { test } from "node:test";
import assert from "node:assert/strict";
import { GOALS, goalsFrom, applyGoals, daysLabel, hhmm, shiftHours, summary, untouched, markStep, stepsActive, FIRST_STEPS, type GoalId } from "../src/shared/onboard.ts";

/** The parts of Settings the welcome touches, as the defaults have them (shared/settings.ts). */
const fresh = (): any => ({
  keep: { enabled: true, thresholdS: 210, workHoursOnly: true, days: [false, true, true, true, true, true, false], startMin: 540, endMin: 1080, pauseInCall: true },
  breakEvery: 60, reminders: { water: { on: true, every: 60 }, stretch: { on: true, every: 50 }, eyes: { on: true, every: 20 }, posture: { on: false, every: 45 } },
  guard: { on: true, list: [] }, hush: { on: true, list: ["OneDrive.exe"] }, callPause: true,
  calendar: { outlook: true, links: [] }, claudeShow: true, github: { on: false }, looseEnds: { on: true, folders: [] },
  brief: true, mode: "work", autostart: true,
});

test("the cards start picked the way the settings already are", () => {
  assert.deepEqual([...goalsFrom(fresh(), { claude: false, gh: false })].sort(), ["calls", "care", "focus", "green"]);
  assert.ok(goalsFrom(fresh(), { claude: true, gh: false }).has("claude"));
  assert.ok(goalsFrom(fresh(), { claude: false, gh: true }).has("dev"));
});

test("a new install has nothing on until you pick it, and skipping keeps it so", () => {
  const s = untouched(fresh());
  assert.deepEqual([...goalsFrom(s, { claude: false, gh: false })], []);
  assert.ok(!s.keep.enabled && !s.autostart && !s.calendar.outlook && !s.guard.on && !s.callPause && !s.hush.on);
  assert.ok(!s.reminders.water.on && !s.reminders.stretch.on && !s.reminders.eyes.on);
  // one card picked: that one, and nothing else
  applyGoals(s, new Set<GoalId>(["care"]), new Set());
  assert.ok(s.reminders.water.on && !s.keep.enabled && !s.calendar.outlook);
});

test("Continue without touching the cards changes nothing", () => {
  for (const found of [{ claude: false, gh: false }, { claude: true, gh: false }, { claude: false, gh: true }]) {
    const s = fresh(), before = JSON.stringify(s);
    const start = goalsFrom(s, found);
    applyGoals(s, new Set(start), start);
    assert.equal(JSON.stringify(s), before);
    // picked off and on again: still nothing
    const again = new Set(start); again.delete("care"); again.add("care");
    applyGoals(s, again, start);
    assert.equal(JSON.stringify(s), before);
  }
});

test("only the cards you changed switch anything", () => {
  const s = fresh();
  const start = goalsFrom(s, { claude: false, gh: false });   // green, care, focus, calls
  const now = new Set(start); now.delete("care"); now.add("dev");
  applyGoals(s, now, start);
  assert.equal(s.reminders.water.on, false);
  assert.equal(s.github.on, true);
  assert.equal(s.claudeShow, true, "the Claude card wasn't touched, so its feature stays as it was");
  assert.equal(s.keep.enabled, true);
});

test("each goal switches exactly its own features", () => {
  const s = fresh();
  applyGoals(s, new Set<GoalId>(["dev"]));
  assert.equal(s.keep.enabled, false);
  assert.equal(s.reminders.water.on, false);
  assert.equal(s.reminders.eyes.on, false);
  assert.equal(s.reminders.posture.on, false, "posture is never switched on by the welcome");
  assert.equal(s.guard.on, false);
  assert.equal(s.callPause || s.hush.on || s.calendar.outlook, false);
  assert.equal(s.github.on, true);
  assert.equal(s.looseEnds.on, true);
  assert.equal(s.claudeShow, false);
  assert.deepEqual(s.hush.list, ["OneDrive.exe"], "lists are kept");
  assert.equal(s.keep.startMin, 540, "hours are the hours step's business");

  const t = fresh();
  applyGoals(t, new Set<GoalId>(GOALS.map((g) => g.id)));
  assert.ok(t.keep.enabled && t.reminders.water.on && t.guard.on && t.callPause && t.claudeShow && t.github.on && t.looseEnds.on);

  const u = fresh();
  applyGoals(u, new Set<GoalId>(["claude"]));
  assert.equal(u.looseEnds.on, true, "Claude Code folders feed loose ends too");
});

test("goals round-trip: what you pick is what the window shows next time", () => {
  for (const pick of [[], ["green"], ["care", "calls"], ["focus", "dev"], GOALS.map((g) => g.id)] as GoalId[][]) {
    const s = fresh();
    applyGoals(s, new Set(pick));
    const back = goalsFrom(s, { claude: pick.includes("claude"), gh: false });
    assert.deepEqual([...back].sort(), [...pick].sort());
  }
});

test("days read the way a work week does", () => {
  const d = (...on: number[]) => [0, 1, 2, 3, 4, 5, 6].map((i) => on.includes(i));
  assert.equal(daysLabel(d(1, 2, 3, 4, 5)), "Mon–Fri");
  assert.equal(daysLabel(d(0, 1, 2, 3, 4, 5, 6)), "Every day");
  assert.equal(daysLabel(d()), "No days");
  assert.equal(daysLabel(d(1, 3, 5)), "Mon, Wed, Fri");
  assert.equal(daysLabel(d(1, 2)), "Mon, Tue");
  assert.equal(daysLabel(d(0, 1, 2, 3, 4)), "Mon–Thu, Sun");
  assert.equal(daysLabel(d(5, 6, 0)), "Fri–Sun");
  assert.equal(daysLabel(d(6, 0)), "Sat, Sun");
  assert.equal(daysLabel(d(2, 3, 4, 5, 6)), "Tue–Sat");
});

test("hours, including shifts across midnight", () => {
  assert.equal(hhmm(540), "09:00");
  assert.equal(hhmm(1380), "23:00");
  assert.equal(hhmm(0), "00:00");
  assert.equal(shiftHours(540, 1080), 9);
  assert.equal(shiftHours(840, 1380), 9);   // 14:00–23:00
  assert.equal(shiftHours(1320, 360), 8);   // 22:00–06:00
  assert.equal(shiftHours(540, 540), 24);
  assert.equal(shiftHours(540, 1050), 8.5);
});

test("the summary says only what's on", () => {
  const s = fresh();
  const g = new Set<GoalId>(["green", "care"]);
  applyGoals(s, g);
  const lines = summary(s, g, { claude: false, gh: false, outlook: false, autostart: true }).map((l) => l.text);
  assert.match(lines[0], /brief.*Mon–Fri, 09:00–18:00/);
  assert.ok(lines.some((l) => /Teams green/.test(l)));
  assert.ok(lines.some((l) => l === "A break every 60 min: a stretch, some water, a rest for your eyes"));
  assert.ok(!lines.some((l) => /Claude|GitHub|Focus|Meeting/i.test(l)));
  assert.match(lines[lines.length - 1], /Start with Windows/);
  const off = summary(s, g, { claude: false, gh: false, outlook: false, autostart: false }).map((l) => l.text);
  assert.match(off[off.length - 1], /no autostart/);
  // connected or not, the line is honest about it
  const cg = new Set<GoalId>(["claude", "dev", "calls"]);
  const a = summary(s, cg, { claude: true, gh: true, outlook: true, autostart: true }).map((l) => l.text).join("|");
  const b = summary(s, cg, { claude: false, gh: false, outlook: false, autostart: true }).map((l) => l.text).join("|");
  assert.match(a, /Tell you when Claude Code finishes/);
  assert.match(a, /from Outlook/);
  assert.match(b, /connect it any time/);
  assert.match(b, /once you sign in/);
});

test("first steps: each counts once, all three end them", () => {
  let f = { done: [] as string[], off: false, since: 1000 };
  const now = 2000;
  assert.equal(stepsActive(f, now), true);
  let r = markStep(f, "menu");
  assert.equal(r.fresh, true); assert.equal(r.all, false);
  f = r.f;
  r = markStep(f, "menu");
  assert.equal(r.fresh, false, "doing it again isn't news");
  f = markStep(f, "pet").f;
  r = markStep(f, "drop");
  assert.equal(r.all, true);
  assert.equal(stepsActive(r.f, now), false);
  assert.equal(FIRST_STEPS.length, 3);
});

test("first steps: hidden, never started, or a week old means none", () => {
  const day = 86_400_000;
  assert.equal(stepsActive({ done: [], off: true, since: 1 }, 2), false);
  assert.equal(stepsActive({ done: [], off: false, since: 0 }, 2), false, "the default: people who installed before");
  assert.equal(stepsActive({ done: [], off: false, since: 1 }, 1 + 6 * day), true);
  assert.equal(stepsActive({ done: [], off: false, since: 1 }, 1 + 7 * day), false);
});
