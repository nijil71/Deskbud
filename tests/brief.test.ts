import { test } from "node:test";
import assert from "node:assert/strict";
import { buildBrief, busyBlocks, freeStretch, countGh, span, type BriefIn, type BriefMeeting } from "../src/services/brief.ts";
import { factIndex, factLine, wikiUrl } from "../src/services/funfact.ts";

// a shift of 14:00–23:00 on a fixed day; times as "HH:MM" for readability
const day = new Date(2026, 11, 8).getTime();
const at = (hm: string) => { const [h, m] = hm.split(":").map(Number); return day + (h * 60 + m) * 60_000; };
const clock = (ms: number) => { const d = new Date(ms); return `${d.getHours()}:${String(d.getMinutes()).padStart(2, "0")}`; };
const mt = (from: string, to: string, title = "Sync", url = ""): BriefMeeting => ({ title, at: at(from), end: at(to), url });
const base = (o: Partial<BriefIn> = {}): BriefIn => ({ now: at("14:05"), shiftEnd: at("23:00"), calendar: "ok", meetings: [], gh: null, loose: 0, weather: "", ...o });

test("brief: overlapping meetings count once", () => {
  assert.deepEqual(busyBlocks([mt("15:00", "16:00"), mt("15:30", "16:30"), mt("18:00", "18:30")], at("14:00"), at("23:00")),
    [[at("15:00"), at("16:30")], [at("18:00"), at("18:30")]]);
});

test("brief: longest free stretch, including the end of the shift", () => {
  const ms = [mt("15:00", "16:00"), mt("16:30", "17:00"), mt("19:00", "22:30")];
  assert.deepEqual(freeStretch(ms, at("14:05"), at("23:00")), { from: at("17:00"), to: at("19:00") });
  // the last bit of the day counts as free time too
  assert.deepEqual(freeStretch([mt("14:30", "20:00")], at("14:05"), at("23:00")), { from: at("20:00"), to: at("23:00") });
  // nothing long enough
  assert.equal(freeStretch([mt("14:30", "22:40")], at("14:05"), at("23:00")), null);
});

test("brief: meetings row lists what's ahead and time in calls", () => {
  const rows = buildBrief(base({ meetings: [mt("15:00", "15:30", "Standup"), mt("17:00", "18:00", "Design review"), mt("09:00", "09:30", "Tomorrow's thing")] }), clock);
  assert.equal(rows[0].text, "2 meetings · 1 h 30 in calls");
  assert.equal(rows[0].note, "15:00 Standup · 17:00 Design review");
  assert.equal(rows[0].act, undefined, "not soon: no Join");
  assert.equal(rows[1].text, "Longest free stretch 18:00–23:00");
});

test("brief: a meeting about to start (or on now) with a link can be joined from the row", () => {
  const soon = buildBrief(base({ meetings: [mt("14:15", "14:45", "Standup", "https://teams.microsoft.com/l/meetup-join/x")] }), clock);
  assert.equal(soon[0].act, "join");
  const live = buildBrief(base({ now: at("14:20"), meetings: [mt("14:15", "14:45", "Standup", "https://zoom.us/j/1")] }), clock);
  assert.match(live[0].note!, /^now Standup/);
  const noLink = buildBrief(base({ meetings: [mt("14:15", "14:45")] }), clock);
  assert.equal(noLink[0].act, undefined);
});

test("brief: no calendar asks for one; the new Outlook (unreadable) gets no meetings row", () => {
  assert.equal(buildBrief(base({ calendar: "new" }), clock).length, 0);
  assert.equal(buildBrief(base({ calendar: "none" }), clock)[0].text, "Connect your calendar");
  // hand-added meetings still show without a calendar
  assert.match(buildBrief(base({ calendar: "none", meetings: [mt("16:00", "16:30")] }), clock)[0].text, /^1 meeting /);
  assert.equal(buildBrief(base(), clock)[0].text, "No meetings for the rest of the day");
});

test("brief: GitHub, loose ends and weather rows only when there's something", () => {
  const todo = [{ note: "app · checks failing" }, { note: "lib · review for kim" }, { note: "lib · review for bo" }, { note: "app · approved, ready to merge" }];
  const g = countGh(todo);
  assert.deepEqual(g, { fail: 1, changes: 0, ready: 1, reviews: 2 });
  const rows = buildBrief(base({ gh: g, loose: 2, weather: "🌧 21°C · Rain. Take an umbrella!" }), clock);
  assert.deepEqual(rows.map((r) => r.icon), ["calendar", "alert", "folder", "cloud"]);
  assert.equal(rows[1].text, "4 things on GitHub");
  assert.equal(rows[1].note, "1 failing check · 2 reviews for you · 1 ready to merge");
  assert.equal(rows[2].text, "2 repos with work only on this PC");
  assert.equal(buildBrief(base({ gh: countGh([]) }), clock).length, 1, "nothing waiting: no GitHub row");
});

test("brief: the fun fact comes last and opens its article", () => {
  const rows = buildBrief(base({ weather: "21°C", fact: { text: "Did you know that pigs can't look up?", url: "https://en.wikipedia.org/wiki/Pig" } }), clock);
  assert.equal(rows.at(-1)!.icon, "bulb");
  assert.equal(rows.at(-1)!.act, "fact");
  assert.equal(buildBrief(base({ fact: null }), clock).some((r) => r.act === "fact"), false);
});

test("fun fact: every fact once per lap, in an order of its own per install", () => {
  for (const [len, seed] of [[3000, 1765432100000], [3000, 1], [7, 99], [12, 1700000000123]]) {
    const lap = new Set(Array.from({ length: len }, (_, n) => factIndex(n, len, seed)));
    assert.equal(lap.size, len, `len ${len} seed ${seed}`);
    assert.ok([...lap].every((i) => i >= 0 && i < len), "in range");
    assert.equal(factIndex(len, len, seed), factIndex(0, len, seed), "the next lap starts over");
  }
  const a = [0, 1, 2].map((n) => factIndex(n, 3000, 1765432100000)), b = [0, 1, 2].map((n) => factIndex(n, 3000, 1765999900000));
  assert.notDeepEqual(a, b);
  assert.equal(factLine("pigs can't look up"), "Did you know that pigs can't look up?");
  assert.equal(wikiUrl("Bill Green (basketball)"), "https://en.wikipedia.org/wiki/Bill_Green_(basketball)");
});

test("brief: span", () => {
  assert.equal(span(45 * 60_000), "45 min");
  assert.equal(span(120 * 60_000), "2 h");
  assert.equal(span(150 * 60_000), "2 h 30");
});

