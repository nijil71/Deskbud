import { test } from "node:test";
import assert from "node:assert/strict";
import { fromOutlook, dedupe, upcoming, minutesLeft } from "../src/services/calendar.ts";
import { tipAllowed } from "../src/services/tips.ts";
import { HELP, searchHelp } from "../src/shared/help.ts";

const row = (o: Partial<Parameters<typeof fromOutlook>[0][number]>) => ({
  uid: "u", title: "Standup", start: "2026-12-02T09:30:00Z", end: "2026-12-02T09:45:00Z", allDay: false,
  busy: 2, resp: 3, status: 1, location: "", url: "", ...o,
});

test("calendar: Outlook rows skip declined and cancelled meetings, keep the Teams link", () => {
  const es = fromOutlook([
    row({ uid: "a", url: "https://teams.microsoft.com/l/meetup-join/abc" }),
    row({ uid: "b", title: "Declined", resp: 4 }),
    row({ uid: "c", title: "Cancelled", status: 5 }),
    row({ uid: "d", title: "Cancelled too", status: 7 }),
    row({ uid: "e", title: "Lunch", busy: 0 }),
    row({ uid: "f", title: "Zoom one", location: "https://acme.zoom.us/j/123" }),
    row({ uid: "g", title: "Broken", start: "nonsense" }),
  ]);
  assert.deepEqual(es.map((e) => e.title), ["Standup", "Lunch", "Zoom one"]);
  assert.match(es[0].url, /teams\.microsoft\.com/);
  assert.equal(es[1].busy, false);
  assert.equal(es[2].url, "https://acme.zoom.us/j/123");
  assert.equal(es[0].start, Date.parse("2026-12-02T09:30:00Z"));
});

test("calendar: the same meeting from Outlook and a link counts once, keeping the link", () => {
  const t = Date.parse("2026-12-02T09:30:00Z");
  const a = { id: "1", title: "Standup", start: t, end: t + 9e5, allDay: false, location: "", url: "", busy: true };
  const b = { ...a, id: "2", title: "standup", start: t + 20_000, url: "https://teams.microsoft.com/l/meetup-join/x" };
  const c = { ...a, id: "3", title: "Retro", start: t };
  const out = dedupe([a, b, c]);
  assert.equal(out.length, 2);
  assert.equal(out.find((e) => e.title === "Standup")!.url, b.url);
});

test("calendar: upcoming merges hand-added meetings and drops all-day, free and finished ones", () => {
  const now = new Date(2026, 11, 2, 9, 0).getTime();
  const ev = (title: string, h: number, m: number, extra = {}) => {
    const start = new Date(2026, 11, 2, h, m).getTime();
    return { id: title, title, start, end: start + 30 * 60_000, allDay: false, location: "", url: "", busy: true, ...extra };
  };
  const list = upcoming([
    ev("Earlier", 7, 0), ev("Standup", 9, 30), ev("All day", 0, 0, { allDay: true, end: now + 86_400_000 }), ev("Focus block", 10, 0, { busy: false }),
  ], [
    { id: "m1", date: "2026-12-02", time: "11:00", title: "1:1" },
    { id: "m2", date: "2026-12-02", time: "09:30", title: "Standup" }, // also in the calendar
    { id: "m3", date: "2026-12-01", time: "11:00", title: "Yesterday" },
  ], now);
  assert.deepEqual(list.map((u) => `${u.title}/${u.source}`), ["Standup/calendar", "1:1/manual"]);
});

test("tips: never on the first day, each once, one a day", () => {
  assert.equal(tipAllowed("mic", {}, 1, "2026-12-02"), false, "first day: the tour");
  assert.equal(tipAllowed("mic", {}, 2, "2026-12-02"), true);
  assert.equal(tipAllowed("mic", { "tip:mic": "ever" }, 9, "2026-12-02"), false);
  assert.equal(tipAllowed("snip", { "tip-day": "2026-12-02" }, 9, "2026-12-02"), false);
  assert.equal(tipAllowed("snip", { "tip-day": "2026-12-01" }, 9, "2026-12-02"), true);
});

test("help: search finds features by the words people use", () => {
  const ids = (q: string) => searchHelp(q).map((h) => h.id);
  assert.ok(ids("mute").includes("mic"));
  assert.ok(ids("pdf").includes("drop") || ids("pdf").includes("convert"));
  assert.ok(ids("codex").includes("agents"));
  assert.ok(ids("palette").includes("launcher"));
  assert.ok(ids("outlook").includes("calendar"));
  assert.ok(ids("pomodoro").includes("focus"));
  assert.ok(ids("TEAMS green").includes("keep"), "case-insensitive, every word");
  assert.deepEqual(ids("zzqx"), []);
  assert.equal(searchHelp("").length, HELP.length);
  assert.equal(new Set(HELP.map((h) => h.id)).size, HELP.length, "ids are unique");
});

test("calendar: the first warning says the real time left when the PC woke up late", () => {
  const says = (min: number) => minutesLeft(min * 60_000);
  assert.deepEqual([5, 4.92, 3.1, 2, 1.3].map(says), [5, 5, 3, 2, 2]);
});
