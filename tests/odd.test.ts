// Strange text for everything on the TypeScript side that reads titles, calendars, lyrics and copies:
// whatever it makes of it, it mustn't throw or hang. (The Rust side has src-tauri/src/odd.rs.)
import { test } from "node:test";
import assert from "node:assert/strict";
import { eventsBetween } from "../src/services/ics.ts";
import { parseLrc, pickLyrics } from "../src/services/lyrics.ts";
import { thingOf, siteOf, appName } from "../src/services/activity.ts";
import { linkName } from "../src/services/calendar.ts";
import { distraction } from "../src/services/guard.ts";
import { matches } from "../src/services/news.ts";
import { portQuery } from "../src/services/ports.ts";
import { abbrProblem } from "../src/services/snippets.ts";
import { searchHelp } from "../src/shared/help.ts";
import { iconize } from "../src/shared/icons.ts";
import { parseVersion, isNewer } from "../src/shared/version.ts";

const BITS = ["", " ", "\n", "\r\n", "\t", "\0", "İ", "ß", "e\u0301", "你好", "שלום", "\u202e", "\ud83d", "👨‍👩‍👧", "❤️", "<b>", "</", "&", "\"", "'", "%", "%2", "\\", "/", "(", ")", "[", "]", "{", "}", "*", "+", "?", "^", "$", "|", ".", "...", "-", " - ", " | ", " — ", ":", ";", "=",
  "0", "-1", "99999999999999999999", "1e999", "v1.2", "2.0.1-test.6", "[00:12.34]", "[99:99]", "[ti:x]", "http://", "https://x.com/?a=%", "localhost:3000", "chrome.exe", "Code.exe", "Google Chrome", "YouTube", "Visual Studio Code", "claude", "{\"a\":1}", "[]", "null",
  "BEGIN:VCALENDAR", "BEGIN:VEVENT", "END:VEVENT", "END:VCALENDAR", "DTSTART:20261224T100000Z", "DTSTART;TZID=Nowhere/At_All:20261224T100000", "DTSTART;VALUE=DATE:20261399", "DTEND:20261224T090000Z", "DURATION:P", "DURATION:-PT99999999H", "RRULE:FREQ=DAILY", "RRULE:FREQ=SECONDLY;INTERVAL=0", "RRULE:FREQ=WEEKLY;BYDAY=XX,MO;COUNT=-5", "RRULE:FREQ=MONTHLY;BYMONTHDAY=31;INTERVAL=0", "RRULE:FREQ=YEARLY;UNTIL=nope", "EXDATE:", "SUMMARY:\\,\\;\\n", "UID:1", "RECURRENCE-ID:20261224T100000Z", "STATUS:CANCELLED"];

function* texts() {
  yield* BITS;
  let x = 12345; // the same ones each run
  const next = (n: number) => { x = (Math.imul(x, 1103515245) + 12345) >>> 0; return Math.floor((x / 2 ** 32) * n); };
  for (let i = 0; i < 3000; i++) {
    const gap = ["", " ", "\n", "\r\n"][next(4)];
    yield Array.from({ length: 1 + next(9) }, () => BITS[next(BITS.length)]).join(gap);
  }
  // calendars that are nearly right
  for (let i = 0; i < 1500; i++) yield ["BEGIN:VCALENDAR", "BEGIN:VEVENT", ...Array.from({ length: 3 + next(5) }, () => BITS[BITS.length - 1 - next(18)]), "END:VEVENT", "END:VCALENDAR"].join("\r\n");
  for (const s of ["a", " - ", "(", "é", "[00:01.00]", "👨‍👩‍👧", "<"]) yield s.repeat(5000);
}

const from = Date.UTC(2026, 11, 24), to = from + 2 * 86_400_000;
const all: Record<string, (t: string) => unknown> = {
  eventsBetween: (t) => eventsBetween(t, from, to),
  parseLrc, pickLyrics: (t) => pickLyrics(t, 1000, t),
  thingOf: (t) => [thingOf("chrome.exe", t), thingOf("Code.exe", t, [t]), thingOf(t, t)],
  siteOf, appName, linkName,
  distraction: (t) => [distraction("chrome.exe", t, "Chrome", [t, "youtube"]), distraction(t, "x", t, ["a"])],
  matches: (t) => [matches(t, ["ai", t.slice(0, 200)]), matches("AI news", [t.slice(0, 200)])],
  portQuery, abbrProblem, searchHelp: (t) => searchHelp(t), iconize, parseVersion, isNewer: (t) => [isNewer(t, "1.0.0"), isNewer("1.0.0", t)],
};

for (const [name, f] of Object.entries(all)) {
  test(`odd text: ${name}`, () => {
    for (const t of texts()) {
      const t0 = performance.now();
      try { f(t); } catch (e) { assert.fail(`${name} throws at ${JSON.stringify(t.slice(0, 200))}: ${e}`); }
      const ms = performance.now() - t0;
      assert.ok(ms < 1500, `${name} takes ${Math.round(ms)} ms at ${JSON.stringify(t.slice(0, 200))}`);
    }
  });
}

test("what's shown as plain text can't become a page's own code", () => {
  for (const t of texts()) assert.ok(!/<(?!\/?(svg|path|circle|rect|line|polyline|polygon|ellipse|g)\b)/i.test(iconize(t)), JSON.stringify(t.slice(0, 80)));
});
