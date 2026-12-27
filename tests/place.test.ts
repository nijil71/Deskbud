import { test } from "node:test";
import assert from "node:assert/strict";
import { labelOf, PlaceKeeper, goneText } from "../src/buddy/place.ts";

const S = 1000, M = 60 * S;
const here = { idleMs: 0, locked: false, inCall: false };
const call = { ...here, inCall: true };
const code = (file: string, id = 1) => ({ id, exe: "code.exe", title: `${file} - Deskbud - Visual Studio Code` });
const page = (title: string, id = 2) => ({ id, exe: "chrome.exe", title: `${title} - Google Chrome` });
const teams = { id: 9, exe: "ms-teams.exe", title: "Chat | Microsoft Teams" };

test("place: windows get the name you'd use for them", () => {
  assert.deepEqual(labelOf("code.exe", "● rig.ts - Deskbud - Visual Studio Code"), { what: "rig.ts", where: "Deskbud · VS Code" });
  assert.deepEqual(labelOf("pycharm64.exe", "shop – cart.py"), { what: "cart.py", where: "shop · PyCharm" });
  assert.deepEqual(labelOf("winword.exe", "Contract.docx - Word"), { what: "Contract.docx", where: "Word" });
  assert.deepEqual(labelOf("chrome.exe", "(2) regex - How do I match a dot? - Stack Overflow - Google Chrome"), { what: "regex - How do I match a dot?", where: "Stack Overflow" });
  assert.deepEqual(labelOf("msedge.exe", "Fractions explained and 4 more pages - Personal - Microsoft\u200b Edge"), { what: "Fractions explained", where: "Edge" });
  assert.deepEqual(labelOf("windowsterminal.exe", "✳ Fix the login bug"), { what: "Fix the login bug", where: "Terminal" });
  // another Windows language: whatever the app calls itself, the file is still there
  assert.equal(labelOf("winword.exe", "Vertrag.docx - Word")!.what, "Vertrag.docx");
});

test("place: chats, private windows, remote desktops, videos and ignored words are never kept", () => {
  for (const [exe, title, cat] of [
    ["ms-teams.exe", "Chat | Microsoft Teams"], ["olk.exe", "Inbox - Outlook"], ["chrome.exe", "Inbox (3) - me@x.com - Gmail - Google Chrome"],
    ["chrome.exe", "Meet - abc-defg-hij - Google Chrome"], ["msedge.exe", "Bank - InPrivate - Microsoft Edge"],
    ["horizon-client.exe", "Win11 Desktop"], ["vmware-view.exe", "Desk"], ["mstsc.exe", "host - Remote Desktop Connection"], ["chrome.exe", "Omnissa Horizon - Google Chrome"],
    ["chrome.exe", "Cats - YouTube - Google Chrome", "video"], ["keepass.exe", "passwords.kdbx - KeePass"], ["explorer.exe", "Program Manager"], ["code.exe", "Visual Studio Code"], ["chrome.exe", ""],
  ]) assert.equal(labelOf(exe, title, cat), null, `${exe}: ${title}`);
  assert.equal(labelOf("winword.exe", "Salary 2026.docx - Word", "", ["salary"]), null);
});

/** twenty minutes of ordinary work: docs, a copy, then typing in rig.ts; a glance at Teams */
function working(k = new PlaceKeeper()) {
  k.fg(code("pose.ts"), "code", 0); k.keys(80, 2 * M);
  k.fg(page("SVG paths - MDN"), "browser", 3 * M);
  k.copied("arc(x, y)", 3.5 * M);
  k.fg(code("rig.ts"), "code", 4 * M);
  for (let t = 4; t < 9; t += 0.5) k.keys(40, t * M);
  k.fg(teams, "teams", 9 * M);
  return k;
}

test("place: a call ends → the file you were in, with the steps before it in order", () => {
  const k = working();
  assert.equal(k.presence(call, 9.2 * M), null);
  k.fg({ id: 9, exe: "ms-teams.exe", title: "Standup | Microsoft Teams" }, "teams", 10 * M);
  assert.equal(k.presence(call, 30 * M), null);
  assert.equal(k.presence(here, 30.1 * M), null, "the mic can drop for a moment");
  const b = k.presence(here, 30.2 * M)!;
  assert.equal(b.place.what, "rig.ts");
  assert.equal(b.place.id, 1);
  assert.equal(b.by, "call");
  assert.deepEqual(b.place.trail.map((s) => s.what), ["pose.ts", "SVG paths", "arc(x, y)"]);
  assert.equal(goneText(b.gone), "21 min");
  assert.equal(k.presence(here, 30.3 * M), null, "once");
});

test("place: short calls, and calls you worked through, interrupt nothing", () => {
  let k = working();
  k.presence(call, 9.2 * M); k.presence(here, 10 * M);
  assert.equal(k.presence(here, 10.1 * M), null, "under two minutes");
  k = working();
  k.presence(call, 9.2 * M); k.keys(400, 15 * M); k.presence(here, 40 * M);
  assert.equal(k.presence(here, 40.1 * M), null, "typed all through it");
  k = working();
  k.presence(call, 9.2 * M); k.fg(code("rig.ts"), "code", 12 * M); k.fg(teams, "teams", 20 * M); k.presence(here, 40 * M);
  assert.equal(k.presence(here, 40.1 * M), null, "went back to it during the call");
});

test("place: your file left in front while you only listen is still an interruption", () => {
  const k = working();
  k.fg(code("rig.ts"), "code", 9.5 * M);
  k.presence(call, 10 * M); k.fg(teams, "teams", 15 * M); k.presence(here, 40 * M);
  assert.equal(k.presence(here, 40.1 * M)!.place.what, "rig.ts");
});

test("place: an interruption inside an interruption keeps the first place", () => {
  const k = working();
  k.presence(call, 9.2 * M); k.presence(here, 20 * M);
  assert.ok(k.presence(here, 20.1 * M));
  k.fg(page("Lunch menu", 5), "browser", 20.2 * M);
  k.presence({ ...here, locked: true }, 22 * M);
  const b = k.presence(here, 60 * M)!;
  assert.equal(b.place.what, "rig.ts");
  assert.equal(b.by, "away");
});

test("place: away counts from your last touch, and a coffee isn't long enough to forget", () => {
  const k = working();
  k.fg(code("rig.ts"), "code", 9.5 * M);
  k.keys(30, 10 * M);
  k.presence({ ...here, idleMs: 5 * M }, 15 * M);
  assert.equal(k.presence(here, 17 * M), null, "seven minutes");
  k.fg(code("rig.ts"), "code", 17 * M); k.keys(30, 19 * M);
  k.presence({ ...here, idleMs: 5 * M }, 24 * M);
  const b = k.presence(here, 50 * M)!;
  assert.equal(goneText(b.gone), "31 min");
});

test("place: going back yourself lets it go; working elsewhere starts a new one", () => {
  const k = working();
  k.presence(call, 9.2 * M); k.presence(here, 20 * M); k.presence(here, 20.1 * M);
  assert.ok(k.held);
  k.fg(code("rig.ts"), "code", 21 * M);
  assert.equal(k.held, null);
  k.fg(page("Invoices", 7), "browser", 22 * M); k.keys(50, 30 * M);
  k.presence(call, 31 * M); k.presence(here, 50 * M);
  assert.equal(k.presence(here, 50.1 * M)!.place.what, "Invoices");
});

test("place: only chats before the call → nothing to hold", () => {
  const k = new PlaceKeeper();
  k.fg(teams, "teams", 0);
  k.presence(call, 10 * M); k.presence(here, 30 * M);
  assert.equal(k.presence(here, 30.1 * M), null);
});

test("place: you ask him to hold it, with a line for later", () => {
  // someone at your desk: a minute away is enough
  let k = working();
  k.fg(code("rig.ts"), "code", 9.5 * M);
  assert.equal(k.hold("  next: the elbow\n", 10 * M).what, "rig.ts");
  k.presence({ ...here, idleMs: 70 * S }, 11.5 * M);
  let b = k.presence(here, 14 * M)!;
  assert.equal(b.place.note, "next: the elbow");
  // or you only went to another window: he has it when you come back to this one
  k = working();
  k.fg(code("rig.ts"), "code", 9.5 * M);
  k.hold("next: the elbow", 10 * M);
  assert.equal(k.fg(code("rig.ts"), "code", 10.1 * M), null, "you haven't left yet");
  assert.ok(k.held);
  assert.equal(k.fg(page("Invoices", 7), "browser", 11 * M), null);
  b = k.fg(code("rig.ts"), "code", 15 * M)!;
  assert.equal(b.place.note, "next: the elbow");
  assert.equal(k.held, null);
  // nothing worth naming in front: the line is kept anyway
  assert.deepEqual([new PlaceKeeper().hold("call mum", 0)].map((p) => [p.id, p.note]), [[0, "call mum"]]);
});

test("place: survives an update installing while you're out, without the trail", () => {
  const k = working();
  k.presence(call, 9.2 * M);
  const saved = JSON.parse(JSON.stringify(k.snapshot()));
  assert.deepEqual(saved.trail, []);
  const k2 = new PlaceKeeper();
  k2.restore(saved, 12 * M);
  k2.presence(here, 40 * M);
  assert.equal(k2.presence(here, 40.1 * M)!.place.what, "rig.ts");
  const k3 = new PlaceKeeper();
  k3.restore(null, 0); k3.restore({} as any, 0);
  assert.equal(k3.held, null);
});

test("place: switched off, everything is forgotten", () => {
  const k = working();
  k.presence(call, 9.2 * M); k.forget();
  assert.equal(k.snapshot(), null);
  k.presence(here, 40 * M);
  assert.equal(k.presence(here, 40.1 * M), null);
});
