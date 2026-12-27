import { test } from "node:test";
import assert from "node:assert/strict";
import { newDay, type DayLog } from "../src/services/activity.ts";
import {
  weekStart, addDays, weekDays, summarizeWeek, weeksWithData, timesheet, timesheetCsv, timesheetMarkdown,
  weekRecap, archive, lastWorkday, emptyWeek, type History,
} from "../src/services/report.ts";

const H = 3600;
function day(k: string, active: number, things: Record<string, number> = {}, extra: Partial<DayLog> = {}): DayLog {
  const d = newDay(k);
  d.active = active;
  for (const [n, s] of Object.entries(things)) d.things[n] = { s, app: "VS Code", kind: "project" };
  return Object.assign(d, extra);
}

test("weeks start on Monday, including across a month and a year", () => {
  assert.equal(weekStart("2026-11-30"), "2026-11-30"); // a Monday
  assert.equal(weekStart("2026-12-06"), "2026-11-30"); // the Sunday after
  assert.equal(weekStart("2026-12-01"), "2026-11-30");
  assert.equal(weekStart("2027-01-01"), "2026-12-28");
  assert.equal(addDays("2026-03-28", 2), "2026-03-30"); // over a DST change
  assert.deepEqual(weekDays("2026-11-30").slice(-1), ["2026-12-06"]);
});

test("week totals add up its days and ignore days outside the week", () => {
  const days = {
    "2026-11-30": day("2026-11-30", 7 * H, { Deskbud: 4 * H }, { focus: 3, calls: 2, callSec: H }),
    "2026-12-01": day("2026-12-01", 6 * H, { Deskbud: 2 * H, Api: H }, { tasks: { "Fix login": { n: 2, s: 3000 } } }),
    "2026-12-06": day("2026-12-06", 10 * 60), // a short Sunday: not a workday
    "2026-12-07": day("2026-12-07", 8 * H),   // next week
  };
  const w = summarizeWeek("2026-11-30", days);
  assert.equal(w.active, 13 * H + 600);
  assert.equal(w.days, 2);
  assert.deepEqual(w.perDay, [7 * H, 6 * H, 0, 0, 0, 0, 600]);
  assert.equal(w.things.Deskbud.s, 6 * H);
  assert.equal(w.focus, 3); assert.equal(w.calls, 2);
  assert.deepEqual(w.tasks["Fix login"], { n: 2, s: 3000 });
  assert.deepEqual(weeksWithData(days, {}, "2026-12-08"), ["2026-12-07", "2026-11-30"]);
});

test("timesheet: rows per item, 'Other' makes each day add up to time at the desk", () => {
  const days = {
    "2026-11-30": day("2026-11-30", 8 * H, { Deskbud: 5 * H, "Budget, Q4": 2 * H, Tiny: 5 * 60 }),
    "2026-12-01": day("2026-12-01", 4 * H, { Deskbud: 3 * H }),
  };
  const t = timesheet("2026-11-30", days);
  assert.deepEqual(t.rows.map((r) => r.name), ["Deskbud", "Budget, Q4"], "under 15 min over the week is left out");
  assert.equal(t.other[0], 1 * H);
  assert.equal(t.other[1], 1 * H);
  for (let i = 0; i < 7; i++) assert.equal(t.rows.reduce((n, r) => n + r.perDay[i], 0) + t.other[i], t.totals[i]);
  const csv = timesheetCsv(t);
  assert.match(csv, /^Item,App,2026-11-30,/);
  assert.match(csv, /\r\n"Budget, Q4",VS Code,2\.0,,/, "commas are quoted");
  assert.match(csv, /At the desk,,8\.0,4\.0,,,,,,12\.0\r\n$/);
  const md = timesheetMarkdown(t);
  assert.equal(md.split("\n")[0].split("|").length - 2, 4, "empty days are dropped: item + 2 days + total");
  assert.match(md, /\| \*\*At the desk\*\* \| \*\*8\.0\*\* \| \*\*4\.0\*\* \| \*\*12\.0\*\* \|$/);
});

test("weekly recap: says something real, compares with last week, stays quiet on tiny weeks", () => {
  const w = { ...emptyWeek("2026-11-30"), active: 32 * H, focus: 9, callSec: 5 * H, things: { Deskbud: { s: 20 * H, app: "VS Code", kind: "project" as const } } };
  assert.equal(weekRecap(w), "This week: 32h at the desk, mostly Deskbud. 9 focus rounds, 5h in calls.");
  assert.match(weekRecap(w, { ...emptyWeek("2026-11-23"), active: 40 * H })!, /Lighter than last week/);
  assert.match(weekRecap(w, { ...emptyWeek("2026-11-23"), active: 20 * H })!, /Busier than last week/);
  assert.equal(weekRecap({ ...emptyWeek("2026-11-30"), active: 2 * H }), null);
});

test("archive: keeps 90 days in full, then folds days into weekly totals", () => {
  const h: History = { days: {}, weeks: {} };
  const old = [day("2026-08-24", 6 * H, { Deskbud: 3 * H }), day("2026-08-25", 5 * H, { Deskbud: H }), day("2026-11-01", 7 * H)];
  archive(h, old, "2026-11-30");
  assert.deepEqual(Object.keys(h.days), ["2026-11-01"], "within 90 days: kept as a day");
  assert.equal(h.weeks["2026-08-24"].active, 11 * H);
  assert.equal(h.weeks["2026-08-24"].things.Deskbud.s, 4 * H);
  // archiving the same day twice (a crash between the two saves) changes nothing
  archive(h, [day("2026-11-01", 7 * H)], "2026-11-30");
  assert.equal(Object.keys(h.days).length, 1);
  // an archived week plus leftover daily logs are summed, not double counted
  const w = summarizeWeek("2026-08-24", { "2026-08-26": day("2026-08-26", 2 * H) }, h.weeks["2026-08-24"]);
  assert.equal(w.active, 13 * H);
  assert.equal(h.weeks["2026-08-24"].active, 11 * H, "the stored rollup isn't changed by summarizing");
});

test("last workday: Friday normally, Saturday for a six-day week, Friday when nothing is set", () => {
  assert.equal(lastWorkday([false, true, true, true, true, true, false]), 5);
  assert.equal(lastWorkday([false, true, true, true, true, true, true]), 6);
  assert.equal(lastWorkday([false, false, false, true, true, false, false]), 4);
  assert.equal(lastWorkday([true, true, true, true, true, false, false]), 4); // Sunday to Thursday
  assert.equal(lastWorkday([true, true, true, true, true, true, true]), 0);
  assert.equal(lastWorkday([false, false, false, false, false, false, false]), 5);
});
