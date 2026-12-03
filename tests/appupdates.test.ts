import { test } from "node:test";
import assert from "node:assert/strict";
import { AppUpdateWatch, appName, newSince, pendingUpdates, updatesLine, EVERY, FIRST, NUDGE_GAP, type AppUpdate } from "../src/services/appupdates.ts";

const u = (name: string, id: string, available = "2.0"): AppUpdate => ({ name, id, version: "1.0", available });
const GIT = u("Git", "Git.Git"), NOTION = u("Notion 7.7.1", "Notion.Notion", "7.46.0"), PY = u("Python 3.13.2 (64-bit)", "Python.Python.3.13");

test("names drop the installed version", () => {
  assert.equal(appName(NOTION), "Notion");
  assert.equal(appName(PY), "Python");
  assert.equal(appName(u("Fast Node Manager", "Schniz.fnm")), "Fast Node Manager");
  assert.equal(appName(u("TortoiseSVN 1.14.9.29743 (64 bit)", "TortoiseSVN.TortoiseSVN")), "TortoiseSVN");
  assert.equal(appName(u("", "Some.App")), "Some.App");
});

test("the line names up to three apps", () => {
  assert.equal(updatesLine([GIT]), "Git has an update");
  assert.equal(updatesLine([GIT, NOTION]), "2 apps have updates: Git and Notion");
  assert.equal(updatesLine([GIT, NOTION, PY]), "3 apps have updates: Git, Notion and Python");
  assert.equal(updatesLine([GIT, NOTION, PY, u("vhs", "charm.vhs")]), "4 apps have updates: Git, Notion, Python and 1 more");
});

test("a skip lasts until a newer version comes out", () => {
  assert.deepEqual(pendingUpdates([GIT, NOTION], { "Notion.Notion": "7.46.0" }), [GIT]);
  assert.deepEqual(pendingUpdates([GIT, { ...NOTION, available: "7.50.0" }], { "Notion.Notion": "7.46.0" }).length, 2);
  assert.deepEqual(newSince([GIT, NOTION], ["Git.Git@2.0"]), [NOTION]);
  assert.deepEqual(newSince([{ ...GIT, available: "2.1" }], ["Git.Git@2.0"]).length, 1, "a newer version is news again");
});

function rig(list: AppUpdate[]) {
  const told: AppUpdate[][] = [];
  let store = { seen: [] as string[], nudged: 0 };
  let calls = 0, on = true, talk = true;
  const w = new AppUpdateWatch({
    on: () => on, skip: () => ({}), active: () => true, mayTalk: () => talk,
    list: async () => { calls++; return list; },
    tell: (news) => told.push(news), changed: () => {},
    load: () => store, save: (v) => { store = v; },
  }, 0);
  return { w, told, get calls() { return calls; }, set on(v: boolean) { on = v; }, set talk(v: boolean) { talk = v; }, list };
}

test("waits until you've settled in, then looks every 6 hours", async () => {
  const r = rig([GIT]);
  await r.w.tick(FIRST - 1);
  assert.equal(r.calls, 0);
  await r.w.tick(FIRST);
  assert.equal(r.calls, 1);
  await r.w.tick(FIRST + EVERY - 1);
  assert.equal(r.calls, 1);
  await r.w.tick(FIRST + EVERY);
  assert.equal(r.calls, 2);
});

test("tells you once about new updates, then not again for 20 hours", async () => {
  const r = rig([GIT, NOTION]);
  await r.w.tick(FIRST);
  assert.equal(r.told.length, 1);
  assert.equal(r.told[0].length, 2);
  r.list.push(PY); // a new one shows up
  r.w.soon(FIRST + 60_000);
  await r.w.tick(FIRST + 60_000);
  assert.equal(r.told.length, 1, "not twice in a day");
  r.w.soon(FIRST + NUDGE_GAP);
  await r.w.tick(FIRST + NUDGE_GAP);
  assert.equal(r.told.length, 2);
  assert.deepEqual(r.told[1].map((x) => x.id), ["Python.Python.3.13"], "only what's new");
});

test("waits for a good moment, and says nothing while switched off", async () => {
  const r = rig([GIT]);
  r.talk = false;
  await r.w.tick(FIRST);
  assert.equal(r.told.length, 0);
  r.talk = true;
  await r.w.tick(FIRST + 1000);
  assert.equal(r.told.length, 1, "told at the next good moment");
  const off = rig([GIT]);
  off.on = false;
  await off.w.tick(FIRST);
  assert.equal(off.calls, 0, "winget isn't run while off");
  assert.equal(off.w.pending.length, 0);
});
