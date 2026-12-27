import { test } from "node:test";
import assert from "node:assert/strict";
import { distraction, Guard, GUARD_DEFAULTS } from "../src/services/guard.ts";
import { shelve, baseName, entries, takeOff, FRESH_MS, type Recent } from "../src/ui/shelf.ts";

const L = [...GUARD_DEFAULTS, "discord.exe", "X"];

test("guard: sites match in browser titles, programs by exe or friendly name", () => {
  assert.equal(distraction("msedge.exe", "(3) Funny cats - YouTube - Personal - Microsoft Edge", "Edge", L), "YouTube");
  assert.equal(distraction("chrome.exe", "r/rust - Reddit", "Chrome", L), "Reddit");
  assert.equal(distraction("Discord.exe", "#general | Friends", "Discord", L), "discord.exe");
  assert.equal(distraction("firefox.exe", "Home / X", "Firefox", L), "X");
  assert.equal(distraction("netflix.exe", "Netflix", "Netflix", L), "Netflix", "an app with that friendly name");
});

test("guard: no false alarms from editors, docs or substrings", () => {
  assert.equal(distraction("code.exe", "youtube-api.ts - deskbud - Visual Studio Code", "VS Code", L), null, "titles only count in browsers");
  assert.equal(distraction("msedge.exe", "Next.js docs - Microsoft Edge", "Edge", L), null, "'X' isn't in 'Next'");
  assert.equal(distraction("msedge.exe", "GitHub - nijil71/Deskbuddy", "Edge", L), null);
  assert.equal(distraction("chrome.exe", "Anything", "Chrome", []), null, "empty list");
  assert.equal(distraction("chrome.exe", "Reddit", "Chrome", ["  ", ""]), null, "blank entries ignored");
});

test("guard: grace, one nudge per visit, a reminder later, snooze, reset", () => {
  const g = new Guard(4000, 90_000);
  // at the idle frame rate checks come every ~1 s; a quick alt-tab through is fine
  assert.equal(g.check("YouTube", 0, true), null);
  assert.equal(g.check("YouTube", 3000, true), null);
  assert.equal(g.check(null, 3500, true), null, "left within the grace");
  assert.equal(g.check("YouTube", 4000, true), null, "back again: grace restarts");
  assert.equal(g.check("YouTube", 8100, true), "YouTube");
  for (let t = 9000; t < 98_000; t += 1000) assert.equal(g.check("YouTube", t, true), null, `quiet at ${t}`);
  assert.equal(g.check("YouTube", 98_200, true), "YouTube", "still there: reminder");
  // a different distraction is a new visit
  assert.equal(g.check("Reddit", 99_000, true), null);
  assert.equal(g.check("Reddit", 103_100, true), "Reddit");
  g.snooze("Reddit", 5 * 60_000, 104_000);
  assert.equal(g.check("Reddit", 200_000, true), null, "snoozed");
  assert.equal(g.check("Reddit", 404_000, true), null, "snooze over: grace first");
  assert.equal(g.check("Reddit", 408_100, true), "Reddit");
  // not focusing: never
  assert.equal(g.check("YouTube", 500_000, false), null);
  assert.equal(g.check("YouTube", 600_000, false), null);
  g.snooze("YouTube", 60 * 60_000, 600_000);
  g.reset();
  assert.equal(g.check("YouTube", 600_000, true), null);
  assert.equal(g.check("YouTube", 604_000, true), "YouTube", "a new round forgets snoozes");
});

test("shelf: newest first, no duplicates (case-insensitive), capped at 30", () => {
  let s = shelve([], [{ path: "C:\\a.txt", dir: false }, { path: "C:\\Docs", dir: true }], 1);
  assert.deepEqual(s.map((i) => i.path), ["C:\\a.txt", "C:\\Docs"]);
  s = shelve(s, [{ path: "c:\\A.TXT", dir: false }, { path: "C:\\b.png", dir: false }, { path: "C:\\b.png", dir: false }], 2);
  assert.deepEqual(s.map((i) => i.path), ["c:\\A.TXT", "C:\\b.png", "C:\\Docs"]);
  assert.equal(s[0].at, 2);
  const many = Array.from({ length: 40 }, (_, i) => ({ path: `C:\\f${i}`, dir: false }));
  assert.equal(shelve(s, many, 3).length, 30);
  assert.equal(shelve(s, [{ path: "", dir: false }], 4).length, 3, "empty paths ignored");
});

test("shelf: names from paths", () => {
  assert.equal(baseName("C:\\Users\\me\\Report.docx"), "Report.docx");
  assert.equal(baseName("C:\\Users\\me\\Projects\\"), "Projects");
  assert.equal(baseName("\\\\server\\share\\x.pdf"), "x.pdf");
});

test("shelf: fresh screenshot / download show up for 15 minutes, newest first, then held items", () => {
  const now = 10 * 60 * 60_000;
  const shot: Recent = { path: "C:\\Pics\\Screenshots\\Screenshot 1.png", at: now - 2 * 60_000, kind: "screenshot" };
  const dl: Recent = { path: "C:\\Downloads\\invoice.pdf", at: now - 60_000, kind: "download" };
  const held = shelve([], [{ path: "C:\\Docs\\plan.docx", dir: false }], now - 3600_000);
  const e = entries(held, [shot, dl], {}, now);
  assert.deepEqual(e.map((x) => x.kind), ["download", "screenshot", "held"]);
  // older than 15 minutes: gone (held items stay as long as you like)
  assert.deepEqual(entries(held, [{ ...shot, at: now - FRESH_MS - 1 }], {}, now).map((x) => x.kind), ["held"]);
  // dropped somewhere: marked used, doesn't come back...
  assert.deepEqual(entries([], [shot, dl], takeOff({}, [dl.path], now - 30_000), now).map((x) => x.kind), ["screenshot"]);
  // ...until a newer file arrives, even with the same name
  assert.equal(entries([], [{ ...dl, at: now }], takeOff({}, [dl.path], now - 30_000), now).length, 1);
  // already held, or the same file found as both screenshot and download: listed once
  assert.equal(entries(shelve([], [{ path: dl.path.toUpperCase(), dir: false }], now), [dl], {}, now).length, 1);
  assert.equal(entries([], [shot, { ...shot, kind: "download" }], {}, now).length, 1);
  // a clock far in the future (bad file time) isn't "fresh" forever
  assert.equal(entries([], [{ ...dl, at: now + 3600_000 }], {}, now).length, 0);
});

test("shelf: cleared once is gone", () => {
  const now = 10 * 60 * 60_000;
  const pic: Recent = { path: "C:\\Downloads\\Photo.jpg", at: now - 5000, kind: "download" };
  // held (or sent from the phone) and the newest download too: it doesn't come back as the download
  assert.deepEqual(entries([], [pic], takeOff({}, [pic.path.toUpperCase()], now), now + 1000), []);
  // cleared while it was still being written: its time moves on a little
  assert.deepEqual(entries([], [{ ...pic, at: now + 800 }], takeOff({}, [pic.path], now), now + 6000), []);
  // Clear covers older ones that only show once the newest is deleted, but not a new one right after
  const all = takeOff({}, [pic.path], now, true);
  const other = { ...pic, path: "C:\\Downloads\\Other.jpg" };
  assert.deepEqual(entries([], [other], all, now + 1000), []);
  assert.equal(entries([], [{ ...other, at: now + 500 }], all, now + 1000).length, 1);
  // × on one leaves the others
  assert.equal(entries([], [other], takeOff({}, [pic.path], now), now).length, 1);
  // old notes are dropped, recent ones kept
  assert.deepEqual(takeOff({ old: now - 3600_000, "c:\\a": now - 1000 }, [], now), { "c:\\a": now - 1000 });
});
