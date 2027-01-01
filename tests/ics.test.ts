import { test } from "node:test";
import assert from "node:assert/strict";
import { eventsBetween, joinLink } from "../src/services/ics.ts";

const cal = (...events: string[]) => ["BEGIN:VCALENDAR", "VERSION:2.0", ...events, "END:VCALENDAR"].join("\r\n");
const day = (iso: string) => [Date.parse(iso + "T00:00:00Z"), Date.parse(iso + "T00:00:00Z") + 86_400_000] as const;
const iso = (ms: number) => new Date(ms).toISOString().slice(0, 16);

// What Outlook publishes: Windows zone names, defined by VTIMEZONE blocks.
const W_EUROPE = `BEGIN:VTIMEZONE
TZID:W. Europe Standard Time
BEGIN:STANDARD
DTSTART:16010101T030000
TZOFFSETFROM:+0200
TZOFFSETTO:+0100
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10
END:STANDARD
BEGIN:DAYLIGHT
DTSTART:16010101T020000
TZOFFSETFROM:+0100
TZOFFSETTO:+0200
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3
END:DAYLIGHT
END:VTIMEZONE`;

test("ics: a single meeting in UTC, with its Teams link", () => {
  const t = cal(`BEGIN:VEVENT
UID:a1
SUMMARY:Design review
DTSTART:20261202T143000Z
DTEND:20261202T151500Z
LOCATION:Microsoft Teams Meeting
X-MICROSOFT-SKYPETEAMSMEETINGURL:https://teams.microsoft.com/l/meetup-join/19%3ameeting_abc%40thread.v2/0?context=%7b%7d
END:VEVENT`);
  const [e] = eventsBetween(t, ...day("2026-12-02"));
  assert.equal(e.title, "Design review");
  assert.equal(iso(e.start), "2026-12-02T14:30");
  assert.equal(e.end - e.start, 45 * 60_000);
  assert.match(e.url, /^https:\/\/teams\.microsoft\.com\/l\/meetup-join\//);
  assert.equal(e.busy, true);
  assert.equal(eventsBetween(t, ...day("2026-12-03")).length, 0);
});

test("ics: Outlook's VTIMEZONE rules, winter and summer", () => {
  const t = cal(W_EUROPE, `BEGIN:VEVENT
UID:standup
SUMMARY:Standup
DTSTART;TZID=W. Europe Standard Time:20260105T093000
DTEND;TZID=W. Europe Standard Time:20260105T094500
RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;WKST=MO
END:VEVENT`);
  // December: CET (+1)
  const dec = eventsBetween(t, ...day("2026-12-02"));
  assert.deepEqual(dec.map((e) => iso(e.start)), ["2026-12-02T08:30"]);
  // July: CEST (+2)
  assert.deepEqual(eventsBetween(t, ...day("2026-07-01")).map((e) => iso(e.start)), ["2026-07-01T07:30"]);
  // weekend: nothing
  assert.equal(eventsBetween(t, ...day("2026-12-05")).length, 0);
  assert.equal(dec[0].end - dec[0].start, 15 * 60_000);
});

test("ics: IANA zones (Google) and Windows names without VTIMEZONE", () => {
  const t = cal(`BEGIN:VEVENT
UID:g1
SUMMARY:Sync with NY
DTSTART;TZID=America/New_York:20261202T100000
DTEND;TZID=America/New_York:20261202T103000
DESCRIPTION:Join with Google Meet: https://meet.google.com/abc-defg-hij\\nOr dial in
END:VEVENT`, `BEGIN:VEVENT
UID:w1
SUMMARY:India call
DTSTART;TZID=India Standard Time:20261202T150000
DTEND;TZID=India Standard Time:20261202T153000
END:VEVENT`);
  const es = eventsBetween(t, ...day("2026-12-02"));
  const ny = es.find((e) => e.title === "Sync with NY")!, ind = es.find((e) => e.title === "India call")!;
  assert.equal(iso(ny.start), "2026-12-02T15:00"); // EST = UTC-5
  assert.equal(ny.url, "https://meet.google.com/abc-defg-hij");
  assert.equal(iso(ind.start), "2026-12-02T09:30"); // IST = UTC+5:30
});

test("ics: COUNT, UNTIL, INTERVAL, EXDATE", () => {
  const t = cal(`BEGIN:VEVENT
UID:c
SUMMARY:Three times
DTSTART:20261130T120000Z
DURATION:PT30M
RRULE:FREQ=DAILY;COUNT=3
END:VEVENT`, `BEGIN:VEVENT
UID:u
SUMMARY:Until Wednesday
DTSTART:20261123T080000Z
DTEND:20261123T083000Z
RRULE:FREQ=DAILY;UNTIL=20261202T080000Z
EXDATE:20261201T080000Z
END:VEVENT`, `BEGIN:VEVENT
UID:i
SUMMARY:Fortnightly
DTSTART:20261104T130000Z
DTEND:20261104T140000Z
RRULE:FREQ=WEEKLY;INTERVAL=2
END:VEVENT`);
  const titles = (d: string) => eventsBetween(t, ...day(d)).map((e) => e.title).sort();
  assert.deepEqual(titles("2026-12-02"), ["Fortnightly", "Three times", "Until Wednesday"]);
  assert.deepEqual(titles("2026-12-01"), ["Three times"], "EXDATE removes the 1st's");
  assert.deepEqual(titles("2026-12-03"), [], "COUNT and UNTIL ran out");
  assert.deepEqual(titles("2026-12-09"), [], "every other week");
  assert.deepEqual(titles("2026-12-16"), ["Fortnightly"]);
});

test("ics: monthly by weekday position, and BYSETPOS", () => {
  const t = cal(`BEGIN:VEVENT
UID:m
SUMMARY:Second Tuesday
DTSTART:20260113T160000Z
DTEND:20260113T170000Z
RRULE:FREQ=MONTHLY;BYDAY=2TU
END:VEVENT`, `BEGIN:VEVENT
UID:l
SUMMARY:Last weekday
DTSTART:20260130T160000Z
DTEND:20260130T170000Z
RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1
END:VEVENT`);
  const all = eventsBetween(t, Date.parse("2026-12-01T00:00:00Z"), Date.parse("2027-01-01T00:00:00Z"));
  assert.deepEqual(all.map((e) => `${e.title} ${iso(e.start).slice(0, 10)}`), ["Second Tuesday 2026-12-08", "Last weekday 2026-12-31"]);
});

test("ics: a moved occurrence and a cancelled one (RECURRENCE-ID)", () => {
  const t = cal(`BEGIN:VEVENT
UID:s
SUMMARY:Weekly 1:1
DTSTART:20261104T100000Z
DTEND:20261104T103000Z
RRULE:FREQ=WEEKLY
END:VEVENT`, `BEGIN:VEVENT
UID:s
RECURRENCE-ID:20261202T100000Z
SUMMARY:Weekly 1:1 (moved)
DTSTART:20261202T150000Z
DTEND:20261202T153000Z
END:VEVENT`, `BEGIN:VEVENT
UID:s
RECURRENCE-ID:20261209T100000Z
STATUS:CANCELLED
DTSTART:20261209T100000Z
DTEND:20261209T103000Z
END:VEVENT`);
  const d2 = eventsBetween(t, ...day("2026-12-02"));
  assert.deepEqual(d2.map((e) => [e.title, iso(e.start)]), [["Weekly 1:1 (moved)", "2026-12-02T15:00"]]);
  assert.equal(eventsBetween(t, ...day("2026-12-09")).length, 0, "cancelled");
  assert.equal(eventsBetween(t, ...day("2026-12-16")).length, 1);
});

test("ics: all-day and free events are marked; folded lines and escapes are read", () => {
  const t = cal(`BEGIN:VEVENT
UID:h
SUMMARY:Holiday
DTSTART;VALUE=DATE:20261202
DTEND;VALUE=DATE:20261203
TRANSP:TRANSPARENT
END:VEVENT`, `BEGIN:VEVENT
UID:f
SUMMARY:Planning\\, Q1 and
  beyond
DTSTART:20261202T110000Z
DTEND:20261202T120000Z
X-MICROSOFT-CDO-BUSYSTATUS:FREE
END:VEVENT`);
  const es = eventsBetween(t, Date.parse("2026-12-01T12:00:00Z"), Date.parse("2026-12-03T12:00:00Z"));
  const h = es.find((e) => e.title === "Holiday")!;
  assert.equal(h.allDay, true);
  assert.equal(h.busy, false);
  const f = es.find((e) => e.title.startsWith("Planning"))!;
  assert.equal(f.title, "Planning, Q1 and beyond");
  assert.equal(f.busy, false);
});

test("ics: a series that started years ago is cheap to expand", () => {
  const t = cal(`BEGIN:VEVENT
UID:old
SUMMARY:Daily since 2015
DTSTART:20150105T090000Z
DTEND:20150105T091500Z
RRULE:FREQ=DAILY
END:VEVENT`);
  const t0 = performance.now();
  const es = eventsBetween(t, ...day("2026-12-02"));
  assert.equal(es.length, 1);
  assert.equal(iso(es[0].start), "2026-12-02T09:00");
  assert.ok(performance.now() - t0 < 50);
});

test("ics: join links from Zoom, Webex, a location or a description", () => {
  assert.equal(joinLink("", "Zoom: https://acme.zoom.us/j/123456789?pwd=abc."), "https://acme.zoom.us/j/123456789?pwd=abc");
  assert.equal(joinLink("https://acme.webex.com/acme/j.php?MTID=m1"), "https://acme.webex.com/acme/j.php?MTID=m1");
  assert.equal(joinLink("Room 4", "nothing here"), "");
  assert.equal(joinLink("Join: <https://teams.microsoft.com/meet/21234567890?p=AbC1>"), "https://teams.microsoft.com/meet/21234567890?p=AbC1");
  assert.equal(joinLink("https://us02web.zoom.us/j/5"), "https://us02web.zoom.us/j/5");
  // somebody else's site that ends the same way gets no Join button
  for (const u of ["https://evilzoom.us/j/1", "https://my-whereby.com/x", "https://notgotomeeting.com/join/1", "https://zoom.us.evil.com/j/1", "https://evilteams.microsoft.com.x.io/meet/1"]) assert.equal(joinLink(u), "", u);
  // Teams wins over a Zoom link further down
  assert.match(joinLink("https://zoom.us/j/1", "https://teams.microsoft.com/l/meetup-join/x"), /teams/);
});

test("ics: month days and weekdays both limit a monthly recurrence", (): void => {
  const calendar = cal(`BEGIN:VEVENT
UID:first-monday
DTSTART:20260105T090000Z
DTEND:20260105T100000Z
RRULE:FREQ=MONTHLY;BYMONTHDAY=1,2,3,4,5,6,7;BYDAY=MO
END:VEVENT`);
  const events = eventsBetween(calendar, Date.parse("2026-01-01T00:00:00Z"), Date.parse("2026-04-01T00:00:00Z"));
  assert.deepEqual(events.map((event: { start: number }): string => iso(event.start)), [
    "2026-01-05T09:00", "2026-02-02T09:00", "2026-03-02T09:00",
  ]);
});

test("ics: negative month days work with daily rules and leap years", (): void => {
  const calendar = cal(`BEGIN:VEVENT
UID:month-end
DTSTART:20240131T090000Z
DTEND:20240131T100000Z
RRULE:FREQ=DAILY;BYMONTHDAY=-1;COUNT=3
END:VEVENT`);
  const events = eventsBetween(calendar, Date.parse("2024-01-01T00:00:00Z"), Date.parse("2024-04-01T00:00:00Z"));
  assert.deepEqual(events.map((event: { start: number }): string => iso(event.start)), [
    "2024-01-31T09:00", "2024-02-29T09:00", "2024-03-31T09:00",
  ]);
});

test("ics: yearly set positions select across all months before counting", (): void => {
  const calendar = cal(`BEGIN:VEVENT
UID:first-monday-of-year
DTSTART:20260105T090000Z
DTEND:20260105T100000Z
RRULE:FREQ=YEARLY;BYMONTH=1,2;BYDAY=MO;BYSETPOS=1,-1;COUNT=3
END:VEVENT`);
  const events = eventsBetween(calendar, Date.parse("2026-01-01T00:00:00Z"), Date.parse("2028-01-01T00:00:00Z"));
  assert.deepEqual(events.map((event: { start: number }): string => iso(event.start)), [
    "2026-01-05T09:00", "2026-02-23T09:00", "2027-01-04T09:00",
  ]);
});
