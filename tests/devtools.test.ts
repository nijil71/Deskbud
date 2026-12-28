import { test } from "node:test";
import assert from "node:assert/strict";
import { parseUsage, current, standing, usageNudge, looseText, untilText, liveEstimate, type Usage } from "../src/services/devtools.ts";

const H = 3600_000;

test("plan usage: reads the host file, ignores junk", () => {
  const u = parseUsage({ at: 5, five_hour: { pct: 62.4, resets_at: 1000 }, seven_day: { pct: 41, resets_at: 2000 } })!;
  assert.deepEqual(u, { at: 5, five: { pct: 62.4, resetsAt: 1_000_000 }, week: { pct: 41, resetsAt: 2_000_000 }, cost: null, context: null });
  assert.equal(parseUsage(null), null);
  assert.equal(parseUsage({ at: 1 }), null, "no windows");
  assert.deepEqual(parseUsage({ at: 1, five_hour: null, seven_day: { pct: 3, resets_at: 9 } })!.five, null);
  const meters = parseUsage({ at: 2, cost_usd: 0.42, context: { pct: 18 } })!;
  assert.equal(meters.cost, 0.42);
  assert.equal(meters.context, 18);
  assert.equal(meters.five, null);
});

test("plan usage: what's too old to be true any more isn't shown", () => {
  const u: Usage = { at: H, five: { pct: 45, resetsAt: 3 * H }, week: { pct: 7, resetsAt: 100 * H }, cost: 1.5, context: 18 };
  assert.deepEqual(standing(u, 2 * H), { five: u.five, week: u.week, cost: 1.5, context: 18 });
  assert.deepEqual(standing(u, 4 * H), { five: null, week: u.week, cost: 1.5, context: 18 }, "reset, not 0% used");
  assert.deepEqual(standing(u, 90 * H), { five: null, week: null, cost: null, context: null }, "days later");
  assert.deepEqual(standing(null, H), { five: null, week: null, cost: null, context: null });
});

test("plan usage: a window past its reset time is unknown", () => {
  assert.equal(current({ pct: 90, resetsAt: 10 }, 11), null);
  assert.deepEqual(current({ pct: 90, resetsAt: 10 }, 9), { pct: 90, resetsAt: 10 });
  assert.equal(current(null, 1), null);
});

test("plan usage: one heads-up at 80 %, one at 95 %, one when a busy window resets", () => {
  const told = new Set<string>();
  const at = (pct: number, now: number, resetsAt = 10 * H): [Usage, number] => [{ at: now, five: { pct, resetsAt }, week: null, cost: null, context: null }, now];
  assert.equal(usageNudge(...at(50, H), told), null);
  assert.equal(usageNudge(...at(82, 2 * H), told)?.kind, "high");
  assert.equal(usageNudge(...at(85, 3 * H), told), null, "said once");
  assert.equal(usageNudge(...at(96, 4 * H), told)?.kind, "almost");
  assert.equal(usageNudge(...at(99, 5 * H), told), null);
  assert.equal(usageNudge(...at(99, 10 * H + 60_000), told)?.kind, "reset", "fresh window after a busy one");
  assert.equal(usageNudge(...at(99, 10 * H + 120_000), told), null);
  // a new window: the thresholds apply again; jumping straight past 95 is one message, not two
  assert.equal(usageNudge(...at(97, 11 * H, 15 * H), told)?.kind, "almost");
  assert.equal(usageNudge(...at(98, 12 * H, 15 * H), told), null);
  // a quiet window resetting isn't news
  const t2 = new Set<string>();
  assert.equal(usageNudge(...at(30, 10 * H + 60_000), t2), null);
  // long after the reset (you were away): not news either
  assert.equal(usageNudge(...at(90, 20 * H), new Set()), null);
});

test("loose ends: plain words per repo", () => {
  const r = { path: "C:\\x", name: "x", branch: "main", dirty: 3, ahead: 2, unpushed_branch: false, other: [], stashes: 1 };
  assert.equal(looseText(r), "3 changed · 2 to push · 1 stash");
  assert.equal(looseText({ ...r, dirty: 0, ahead: 0, stashes: 0, unpushed_branch: true, branch: "idea" }), "idea never pushed");
  assert.equal(looseText({ ...r, dirty: 0, ahead: 0, stashes: 2, other: ["a", "b"] }), "2 branches not pushed · 2 stashes");
  assert.equal(looseText({ ...r, dirty: 0, ahead: 0, stashes: 0, other: ["fix"] }), "branch fix not pushed");
});

test("estimate: only a window that's still running counts", () => {
  const e = { active: true, started_at: 0, resets_at: 5 * H, tokens: 10, busiest: 20, pct: 50 };
  assert.equal(liveEstimate(e, H), e);
  assert.equal(liveEstimate(e, 5 * H), null, "ended since it was computed");
  assert.equal(liveEstimate({ ...e, active: false }, H), null);
  assert.equal(liveEstimate(null, H), null);
});

test("time left in words", () => {
  assert.equal(untilText(45 * 60_000, 0), "45 min");
  assert.equal(untilText(2 * H, 0), "2 h");
  assert.equal(untilText(2 * H + 5 * 60_000, 0), "2 h 5 min");
  assert.equal(untilText(-5, 0), "0 min");
});

import { portQuery, portName, devServers, type Listener } from "../src/services/ports.ts";

test("ports: what counts as a port in the launcher", () => {
  for (const [q, n] of [["3000", 3000], [":5173", 5173], ["port 8080", 8080], ["Port8080", 8080], ["localhost:4200", 4200], ["127.0.0.1:9229", 9229]] as const)
    assert.equal(portQuery(q), n, q);
  for (const q of ["3", "70000", "notepad", "3000 x", "", "port"]) assert.equal(portQuery(q), null, q);
});

test("ports: names and which ones are listed", () => {
  const l = (o: Partial<Listener>): Listener => ({ port: 3000, pid: 1, exe: "node.exe", label: "", project: "", local: true, dev: true, keep: "", ...o });
  assert.equal(portName(l({ label: "vite" })), "vite (node)");
  assert.equal(portName(l({})), "node");
  assert.equal(portName(l({ exe: "tool.exe", label: "tool" })), "tool", "no '(tool)' twice");
  assert.equal(portName(l({ exe: "" })), "process 1");
  const list = devServers([l({ port: 8080 }), l({ port: 5173 }), l({ port: 135, dev: false }), l({ port: 2375, keep: "a Docker or WSL port: stop it there" })]);
  assert.deepEqual(list.map((x) => x.port), [5173, 8080]);
});
