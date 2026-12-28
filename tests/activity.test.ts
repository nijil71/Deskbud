import { test } from "node:test";
import assert from "node:assert/strict";
import { siteOf, thingOf, appBreakdown, appName, newDay, ActivityLog } from "../src/services/activity.ts";

test("a site is named by the part of the title that names it", () => {
  assert.equal(siteOf("Inbox (3) - me@x.com - Gmail - Brave"), "Gmail");
  assert.equal(siteOf("How to cook rice - YouTube - Brave"), "YouTube");
  assert.equal(siteOf("Dashboard | Vercel - Google Chrome"), "Vercel");
  assert.equal(siteOf("Why? - Stack Overflow - Personal - Microsoft​ Edge"), "Stack Overflow");
  assert.equal(siteOf("Claude - Brave"), "Claude");
});

test("the page's own words don't decide the site", () => {
  assert.equal(siteOf("Claude is amazing : r/ClaudeAI - Brave"), "Reddit");
  assert.equal(siteOf("I love Claude, here's why - Medium - Brave"), "Medium");
});

test("a title that's only the page's name stays unnamed (it's private)", () => {
  assert.equal(siteOf("My secret project plan - Brave"), null);
  assert.equal(siteOf("New Tab - Brave"), null);
  assert.equal(siteOf("A long title that reads like a sentence. - Brave"), null);
});

test("dev servers and domain titles", () => {
  assert.equal(siteOf("localhost:1420 - Brave"), "localhost");
  assert.equal(siteOf("Amazon.in: Online Shopping - Brave"), "Amazon.in");
});

test("GitHub keeps the repo", () => {
  assert.deepEqual(thingOf("brave.exe", "Fix bug · Issue #12 · owner/repo · GitHub - Brave"), { name: "GitHub: owner/repo", kind: "site" });
});

test("Windows' own windows get real names", () => {
  assert.equal(appName("SearchHost.exe"), "Start menu");
  assert.equal(appName("pickerhost.exe"), "File dialog");
  assert.equal(appName("deskbud.exe"), "Deskbud");
  assert.equal(appName("unknownthing.exe"), "Unknownthing");
});

test("apps add up to the whole day, named things under their app", () => {
  const d = newDay("2026-12-04");
  d.apps = { Brave: 9960, "VS Code": 4380, Teams: 1800, Terminal: 600, Taskmgr: 20, Lockapp: 15 };
  d.things = { Reddit: { s: 360, app: "Brave", kind: "site" }, Deskbud: { s: 4380, app: "VS Code", kind: "project" } };
  const rows = appBreakdown(d);
  assert.deepEqual(rows.map((r) => r.app), ["Brave", "VS Code", "Teams", "Terminal", "2 other apps"]);
  assert.equal(rows.reduce((x, r) => x + r.s, 0), Object.values(d.apps).reduce((x, s) => x + s, 0));
  assert.deepEqual(rows[0].things, [["Reddit", 360]]);
  assert.equal(rows[0].other, 9600);
  assert.equal(rows[1].other, 0);
});

test("time is kept per app and category, so a browser can be both browsing and video", () => {
  const real = Date.now;
  let now = new Date(2026, 0, 5, 10, 0).getTime();
  Date.now = () => now;
  try {
    const log = new ActivityLog();
    const spend = (exe: string, title: string, cat: string) => {
      log.foreground(exe, title, cat); // (credits the app before it first)
      log.presence(0, false, false);
      now += 10_000;
      log.presence(0, false, false);
    };
    spend("chrome.exe", "News - Google Chrome", "browser");
    spend("chrome.exe", "Song - YouTube - Google Chrome", "video");
    const d = log.day;
    assert.deepEqual(d.appCats, { Chrome: { browser: 10, video: 10 } });
    assert.deepEqual(d.cats, { browser: 10, video: 10 });
  } finally { Date.now = real; }
});
