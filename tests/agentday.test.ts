import { test } from "node:test";
import assert from "node:assert/strict";
import { approvalsSub, dayBounds, fmtLongest, inDay, mixLine, statsForDay } from "../src/services/agentday.ts";
import type { AgentEvent } from "../src/services/agents.ts";

const day = "2026-12-26";
const at = (h: number, m = 0, s = 0) => new Date(2026, 11, 26, h, m, s).getTime();
const ev = (e: Partial<AgentEvent> & { event: string; ts: number }): AgentEvent => ({
  project: "Deskbud", session: "s1", agent: "claude", ...e,
});

test("day bounds are local midnight to the next midnight", () => {
  const { start, end } = dayBounds(day);
  assert.equal(new Date(start).getHours(), 0);
  assert.equal(end - start, 24 * 3600_000);
  assert.equal(inDay(at(0, 0, 0), day), true);
  assert.equal(inDay(at(23, 59, 59), day), true);
  assert.equal(inDay(end, day), false);
  assert.equal(inDay(start - 1, day), false);
});

test("empty day stays empty and still formats cleanly", () => {
  const s = statsForDay([], day);
  assert.equal(s.empty, true);
  assert.equal(s.tasksFinished, 0);
  assert.equal(s.longestRunMs, 0);
  assert.equal(fmtLongest(0), "—");
  assert.equal(mixLine(s.mix), "No agent activity yet");
  assert.equal(approvalsSub(s), "none yet");
});

test("counts finished tasks, approvals, longest run and agent mix", () => {
  const events: AgentEvent[] = [
    ev({ event: "prompt", session: "a", ts: at(9, 0) }),
    ev({ event: "stop", session: "a", ts: at(9, 14) + 20_000 }),
    ev({ event: "prompt", session: "b", agent: "codex", ts: at(10, 0) }),
    ev({ event: "stop", session: "b", agent: "codex", ts: at(10, 4) }),
    ev({ event: "prompt", session: "c", agent: "cursor", ts: at(11, 0) }),
    ev({ event: "allow", session: "c", agent: "cursor", ts: at(11, 1) }),
    ev({ event: "deny", session: "a", ts: at(11, 2) }),
    ev({ event: "stop", session: "c", agent: "cursor", ts: at(11, 8) }),
    // yesterday: ignored
    ev({ event: "prompt", session: "z", ts: at(9, 0) - 24 * 3600_000 }),
    ev({ event: "stop", session: "z", ts: at(9, 30) - 24 * 3600_000 }),
  ];
  const s = statsForDay(events, day, 1.25);
  assert.equal(s.empty, false);
  assert.equal(s.tasksFinished, 3);
  assert.equal(s.allowed, 1);
  assert.equal(s.denied, 1);
  assert.equal(s.longestRunMs, 14 * 60_000 + 20_000);
  assert.equal(fmtLongest(s.longestRunMs), "14m 20s");
  assert.deepEqual(s.mix, { claude: 1, codex: 1, cursor: 1 });
  assert.equal(s.costUsd, 1.25);
  assert.match(mixLine(s.mix), /Claude Code 1/);
  assert.equal(approvalsSub(s), "1 allowed · 1 denied");
});

test("a run that started yesterday still counts if it finished today", () => {
  const start = at(0, 0) - 20 * 60_000;
  const s = statsForDay([
    ev({ event: "prompt", ts: start }),
    ev({ event: "stop", ts: at(0, 10) }),
  ], day);
  assert.equal(s.tasksFinished, 1);
  assert.equal(s.longestRunMs, 30 * 60_000);
});

test("bad cost values are dropped", () => {
  assert.equal(statsForDay([ev({ event: "prompt", ts: at(9) })], day, Number.NaN).costUsd, undefined);
  assert.equal(statsForDay([ev({ event: "prompt", ts: at(9) })], day, -1).costUsd, undefined);
});
