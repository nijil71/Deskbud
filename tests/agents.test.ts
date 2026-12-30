import { test } from "node:test";
import assert from "node:assert/strict";
import {
  AttentionInbox, FINISHED_SHOW_MS, FinishedGlance, RUNNING_MS, STUCK_MS, agentLabel, clampBox, fmtWait, inboxFrom, mayAllow, pillSummary, sessionKey, wentTo, type AgentEvent,
} from "../src/services/agents.ts";
import { aboutHtml, answerHtml } from "../src/shared/attnrows.ts";

const t0 = Date.parse("2026-12-26T10:00:00");
const ev = (e: Partial<AgentEvent> & { event: string; ts: number }): AgentEvent => ({
  project: "Deskbud", session: "s1", agent: "claude", ...e,
});

test("session keys keep Claude, Codex and Cursor apart", () => {
  assert.equal(sessionKey({ agent: "claude", session: "a" }), "claude:a");
  assert.equal(sessionKey({ agent: "codex", session: "a" }), "codex:a");
  assert.equal(sessionKey({ agent: "cursor", project: "Deskbud" }), "cursor:Deskbud");
  assert.equal(agentLabel("claude"), "Claude Code");
});

test("the pill shows a finished session for a minute at the PC; waiting stays", () => {
  const evs = [ev({ event: "prompt", session: "fin", ts: t0 }), ev({ event: "stop", session: "fin", ts: t0 + 1000 })];
  const box = inboxFrom(evs), g = new FinishedGlance();
  const rows = () => box.rows(t0 + 20 * 60_000), label = () => pillSummary(g.pill(rows()))?.label ?? "";
  assert.equal(label(), "1 finished");
  g.tick(rows(), 10 * 60_000, false); // you were away: it's still news
  assert.equal(label(), "1 finished");
  g.tick(rows(), FINISHED_SHOW_MS, true);
  assert.equal(label(), "");
  assert.equal(rows().length, 1); // the list still has it
  // it goes on and finishes again: that's new. Looking at the list is enough
  box.handle(ev({ event: "prompt", session: "fin", ts: t0 + 5000 }));
  box.handle(ev({ event: "stop", session: "fin", ts: t0 + 9000 }));
  assert.equal(label(), "1 finished");
  g.looked(rows());
  assert.equal(label(), "");
  // one that waits for you never goes by itself
  box.handle(ev({ event: "notify", session: "w", ts: t0 + 9000, message: "needs you" }));
  g.tick(rows(), 60 * 60_000, true);
  assert.equal(label(), "1 waiting");
});

test("wait clock uses tabular minutes and seconds", () => {
  assert.equal(fmtWait(9_000), "9s");
  assert.equal(fmtWait(134_000), "2m 14s");
  assert.equal(fmtWait(3_600_000 + 4 * 60_000), "1h 04m");
});

test("waiting beats stuck beats finished, then longest wait first", () => {
  const now = t0 + 20 * 60_000;
  const box = inboxFrom([
    ev({ event: "prompt", session: "fin", ts: t0 }),
    ev({ event: "stop", session: "fin", ts: t0 + 60_000, message: "done" }),
    ev({ event: "prompt", session: "stuck-new", agent: "codex", ts: t0 + 10 * 60_000 }),
    ev({ event: "prompt", session: "stuck-old", agent: "cursor", ts: t0 }),
    ev({ event: "notify", session: "wait-new", ts: t0 + 12 * 60_000, message: "Needs permission" }),
    ev({ event: "notify", session: "wait-old", agent: "codex", ts: t0 + 2 * 60_000, message: "Approve edit" }),
  ]);
  const rows = box.rows(now);
  assert.deepEqual(rows.map((r) => r.state), ["waiting", "waiting", "stuck", "stuck", "finished"]);
  assert.equal(rows[0].session, "wait-old");
  assert.equal(rows[1].session, "wait-new");
  assert.equal(rows[2].session, "stuck-old");
  assert.equal(rows[3].session, "stuck-new");
  assert.equal(rows[4].session, "fin");
});

test("stuck detection waits for the threshold and resets on progress", () => {
  const box = new AttentionInbox();
  box.handle(ev({ event: "prompt", ts: t0 }));
  box.handle(ev({ event: "pre", ts: t0 + 30_000, act: "edit" }));
  assert.equal(box.rows(t0 + 30_000 + STUCK_MS - 1).length, 0, "still progressing");
  const stuck = box.rows(t0 + 30_000 + STUCK_MS);
  assert.equal(stuck.length, 1);
  assert.equal(stuck[0].state, "stuck");
  assert.match(stuck[0].context, /Editing code/);
  box.handle(ev({ event: "tool", ts: t0 + 30_000 + STUCK_MS + 5_000 }));
  assert.equal(box.rows(t0 + 30_000 + STUCK_MS + 6_000).length, 0, "a tool call is progress");
});

test("a long command isn't stuck while it runs, and a visited stuck one stays off until it moves on", () => {
  const box = inboxFrom([ev({ event: "prompt", ts: t0 }), ev({ event: "pre", ts: t0, act: "test", call: "a" }), ev({ event: "pre", ts: t0, act: "read", call: "b" }), ev({ event: "tool", ts: t0 + 1000, act: "read", call: "b" })]);
  assert.equal(box.rows(t0 + 10 * 60_000).length, 0, "its tests are still running");
  assert.equal(box.rows(t0 + 1000 + RUNNING_MS)[0].state, "stuck", "but not for ever");
  const back = t0 + 11 * 60_000;
  box.handle(ev({ event: "tool", ts: back, act: "test", call: "a" }));
  const row = box.rows(back + STUCK_MS)[0];
  assert.equal(row.state, "stuck", "nothing runs now");
  box.dismiss(row.key, back + STUCK_MS);
  assert.equal(box.rows(back + STUCK_MS + 60_000).length, 0, "you went to look");
  box.handle(ev({ event: "tool", ts: back + 20 * 60_000 }));
  assert.equal(box.rows(back + 20 * 60_000 + STUCK_MS).length, 1, "it moved on and stopped again");
});

test("an answered request does not reopen as waiting after allow and stop", () => {
  const rows = inboxFrom(
    [
      ev({ event: "prompt", ts: t0 }),
      ev({ event: "perm", id: "p1", ts: t0 + 1000, detail: "cargo test" }),
      ev({ event: "allow", id: "p1", ts: t0 + 2000 }),
      ev({ event: "stop", ts: t0 + 40_000 }),
    ],
    [{ id: "p1", agent: "claude", session: "s1", project: "Deskbud", tool: "Bash", detail: "cargo test", ts: t0 + 1000 }],
  ).rows(t0 + 41_000);
  assert.equal(rows.length, 1);
  assert.equal(rows[0].state, "finished");
  assert.equal(rows[0].permId, undefined);
});

test("a timed-out permission leaves the waiting queue", () => {
  const box = inboxFrom(
    [ev({ event: "prompt", ts: t0 })],
    [{ id: "p-timeout", agent: "claude", session: "s1", project: "Deskbud", tool: "Bash", detail: "cargo test", ts: t0 + 1000 }],
  );
  assert.equal(box.rows(t0 + 2000)[0].state, "waiting");
  box.dropPerm("p-timeout");
  assert.equal(box.rows(t0 + 3000).length, 0, "no longer waiting once the request is gone");
});

test("a timed-out permission stays gone when the log is read again", () => {
  const log = [ev({ event: "prompt", ts: t0 }), ev({ event: "perm", id: "p1", ts: t0 + 1000, detail: "cargo test" })];
  assert.equal(inboxFrom(log).rows(t0 + 30_000)[0].permId, "p1");
  assert.equal(inboxFrom([...log, ev({ event: "cancel", id: "p1", ts: t0 + 61_000 })]).rows(t0 + 62_000).length, 0);
  // the hook was stopped, so no line says how it ended: no buttons that do nothing
  assert.ok(inboxFrom(log).rows(t0 + 12 * 60_000).every((r) => r.state !== "waiting" && !r.permId));
});

test("permission handles stay on waiting rows until allow or deny", () => {
  const box = inboxFrom(
    [ev({ event: "prompt", ts: t0 })],
    [{ id: "p1", agent: "claude", session: "s1", project: "Deskbud", tool: "Bash", detail: "cargo test", ts: t0 + 1000 }],
  );
  let rows = box.rows(t0 + 2000);
  assert.equal(rows[0].state, "waiting");
  assert.equal(rows[0].permId, "p1");
  assert.equal(rows[0].context, "cargo test");
  box.handle(ev({ event: "allow", id: "p1", ts: t0 + 3000 }));
  rows = box.rows(t0 + 4000);
  assert.equal(rows.length, 0, "back to work, not needing attention");
});

test("dismiss hides a finished row until the session moves again", () => {
  const box = inboxFrom([
    ev({ event: "prompt", ts: t0 }),
    ev({ event: "stop", ts: t0 + 40_000 }),
  ]);
  assert.equal(box.rows(t0 + 41_000)[0].state, "finished");
  box.dismiss("claude:s1", t0 + 42_000);
  assert.equal(box.rows(t0 + 43_000).length, 0);
  box.handle(ev({ event: "prompt", ts: t0 + 50_000 }));
  box.handle(ev({ event: "notify", ts: t0 + 51_000, message: "Need you" }));
  assert.equal(box.rows(t0 + 52_000)[0].state, "waiting");
});

test("the same session is one row across duplicate events", () => {
  const events: AgentEvent[] = [
    ev({ event: "prompt", ts: t0 }),
    ev({ event: "prompt", ts: t0 }),
    ev({ event: "notify", ts: t0 + 1000, message: "Need you" }),
    ev({ event: "notify", ts: t0 + 1000, message: "Need you" }),
  ];
  const rows = inboxFrom(events).rows(t0 + 2000);
  assert.equal(rows.length, 1);
  assert.equal(rows[0].key, "claude:s1");
});

test("the attention pill names the highest-priority state and its count", () => {
  assert.equal(pillSummary([]), null);
  const mixed = inboxFrom([
    ev({ event: "prompt", session: "fin", ts: t0 }),
    ev({ event: "stop", session: "fin", ts: t0 + 40_000 }),
    ev({ event: "prompt", session: "stuck", agent: "codex", ts: t0 }),
    ev({ event: "notify", session: "w1", ts: t0 + 1000, message: "Need you" }),
    ev({ event: "notify", session: "w2", agent: "cursor", ts: t0 + 2000, message: "Need you" }),
  ]).rows(t0 + STUCK_MS + 1000);
  assert.deepEqual(pillSummary(mixed), { state: "waiting", count: 2, label: "2 waiting" });
  const stuckOnly = mixed.filter((r) => r.state !== "waiting");
  assert.equal(pillSummary(stuckOnly)?.label, "1 stuck");
  assert.equal(pillSummary(stuckOnly.filter((r) => r.state === "finished"))?.label, "1 finished");
});

test("clampBox keeps a popover inside the visible area", () => {
  const area = { x0: 4, y0: 4, x1: 400, y1: 300 };
  assert.deepEqual(clampBox(180, -40, 220, 160, area), { left: 180, top: 4 });
  assert.deepEqual(clampBox(300, 200, 220, 160, area), { left: 180, top: 140 });
  assert.deepEqual(clampBox(20, 20, 80, 40, area), { left: 20, top: 20 });
});

test("working sessions that are still moving stay out of the inbox", () => {
  const box = inboxFrom([
    ev({ event: "prompt", ts: t0 }),
    ev({ event: "pre", ts: t0 + 5_000, act: "test" }),
  ]);
  assert.equal(box.rows(t0 + 6_000).length, 0);
});

test("Allow only shows next to the whole request", () => {
  const long = `cd x && ${"echo hi && ".repeat(30)}rm -rf build`;
  const log = ev({ event: "perm", id: "p1", tool: "Bash", detail: long, ts: t0 });
  // the events log alone: one line of it, so nothing to allow yet
  const box = inboxFrom([log]);
  assert.equal(mayAllow(box.rows(t0 + 1)[0]), false);
  box.applyPerm({ id: "p1", session: "s1", agent: "claude", tool: "Bash", detail: long, preview: "+ x", ts: t0 });
  // the log's line can also come second: it doesn't take the request away
  box.handle({ ...log, detail: "cd x" });
  const [r] = box.rows(t0 + 1);
  assert.deepEqual(r.request, { tool: "Bash", detail: long, preview: "+ x" });
  assert.equal(mayAllow(r), true);
  assert.ok(aboutHtml(r).includes("rm -rf build") && aboutHtml(r).includes("+ x"), "all of it, and what changes");
  assert.match(answerHtml(r, "", "a"), /Allow.*Deny/s);
  // the next request of that session starts over
  box.handle(ev({ event: "perm", id: "p2", tool: "Bash", detail: "ls", ts: t0 + 5 }));
  assert.equal(mayAllow(box.rows(t0 + 6)[0]), false);
  box.applyPerm({ id: "p2", session: "s1", agent: "claude", tool: "Write", detail: "a", cut: true, ts: t0 + 5 });
  const cut = answerHtml(box.rows(t0 + 6)[0], "", "a");
  assert.ok(!cut.includes("Allow") && cut.includes("Deny"));
});

test("a question from Claude waits in the inbox without Allow or Deny", () => {
  const box = new AttentionInbox();
  box.applyPerm({ id: "q1", session: "s", project: "Deskbud", tool: "AskUserQuestion", detail: "", ts: 1000 });
  const [r] = box.rows(2000);
  assert.equal(r.state, "waiting");
  assert.equal(r.permCut, true, "so no Allow button");
  assert.match(r.context, /question/);
});

test("a stuck agent whose request nobody answered is marked, until it moves on", () => {
  const log = [ev({ event: "prompt", ts: t0 }), ev({ event: "perm", id: "p1", ts: t0 + 1000, detail: "cargo test" })];
  const box = inboxFrom(log);
  const late = box.rows(t0 + 20 * 60_000);
  assert.equal(late[0].state, "stuck");
  assert.equal(late[0].asked, true);
  box.handle(ev({ event: "tool", ts: t0 + 21 * 60_000 }));
  const again = box.rows(t0 + 40 * 60_000);
  assert.equal(again[0].state, "stuck");
  assert.equal(again[0].asked, undefined);
});

test("a row keeps its session's name and its id in the Claude app, and takes a new name", () => {
  const box = new AttentionInbox();
  box.handle(ev({ event: "prompt", ts: 1000, title: "Old name", host: "local_12345678" }));
  box.handle(ev({ event: "pre", ts: 2000 }));
  box.handle(ev({ event: "stop", ts: 3000, title: "Fix the login" }));
  box.handle(ev({ event: "stop", ts: 3000, session: "s2" }));
  const rows = box.rows(4000);
  assert.deepEqual(rows.map((r) => [r.session, r.title, r.host]), [["s1", "Fix the login", "local_12345678"], ["s2", "", ""]]);
});

test("Go to it says where you are, or that the window is gone", () => {
  const at = (exe: string, opened = false) => ({ exe, opened });
  assert.match(wentTo(at("claude.exe", true), "Fix the login"), /Here it is: “Fix the login”/, "the session itself is open");
  assert.match(wentTo(at("claude.exe"), "shop"), /Claude.*“shop”/, "only the Claude app: which session to pick");
  assert.match(wentTo(at("windowsterminal.exe"), "shop"), /Here it is: “shop”/);
  assert.match(wentTo(at(""), ""), /the session/, "a program we couldn't name");
  assert.match(wentTo(null, "shop"), /can't find/);
});
