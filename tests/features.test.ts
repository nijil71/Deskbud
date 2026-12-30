import { test } from "node:test";
import assert from "node:assert/strict";
import { isVideoLink } from "../src/shared/links.ts";
import { ClaudeWatcher, WaitAlarm, WAIT_SOUND_AFTER, DONE_SHOW_MS, fmtDur, countLabel, type ClaudeEvent } from "../src/services/claude.ts";
import { MENU_ITEMS, MENU_DEFAULTS, MENU_FIRST_DEFAULTS, menuShows, menuPlace, shorterMenu, splitMenu } from "../src/shared/menu.ts";
import { isSum, launchRows, menuFits } from "../src/shared/launch.ts";
import { HOTKEYS, comboFrom, takenKeys, takenLine, useHotkeys, withKeys } from "../src/shared/hotkeys.ts";
import { topLine, type TopInput } from "../src/ui/topline.ts";

test("video links: single videos yes, channels/home pages/other sites no", () => {
  for (const u of ["https://www.youtube.com/watch?v=abc", "https://youtu.be/abc", "https://www.youtube.com/shorts/abc",
    "https://vimeo.com/123", "https://x.com/someone/status/1", "https://www.instagram.com/reel/xyz/", "https://m.youtube.com/watch?v=a"])
    assert.ok(isVideoLink(u), u);
  for (const u of ["https://www.youtube.com/", "https://www.youtube.com/@channel", "https://example.com/video.mp4",
    "https://notyoutube.com/watch?v=1", "https://vimeo.com/", "not a url"])
    assert.ok(!isVideoLink(u), u);
});

const ev = (event: ClaudeEvent["event"], ts: number, message = "", session = "s1"): ClaudeEvent => ({ event, ts, message, session, project: "deskbud" });

test("claude: long task → done; short task → nothing", () => {
  const w = new ClaudeWatcher();
  w.handle(ev("prompt", 0));
  assert.equal(w.working, 1);
  assert.deepEqual(w.handle(ev("stop", 60_000)), { kind: "done", dur: 60_000 });
  assert.equal(w.working, 0);
  w.handle(ev("prompt", 100_000));
  assert.equal(w.handle(ev("stop", 105_000)), null, "5 s task: you saw it");
  // the real trace from your machine: 192 s and 167 s tasks must alert
  w.handle(ev("prompt", 200_000)); assert.deepEqual(w.handle(ev("stop", 392_000)), { kind: "done", dur: 192_000 });
});

test("claude: permission prompts alert; the idle reminder after a stop doesn't", () => {
  const w = new ClaudeWatcher();
  w.handle(ev("prompt", 0));
  assert.deepEqual(w.handle(ev("notify", 10_000, "Claude needs your permission to use Bash")), { kind: "needs" });
  w.handle(ev("stop", 60_000));
  assert.equal(w.handle(ev("notify", 120_000, "Claude is waiting for your input")), null);
  assert.deepEqual(w.handle(ev("notify", 120_000, "Claude is waiting for your input", "s2")), { kind: "needs" });
});

test("claude counter: working, needs you, back to work after approval, gone when done or closed", () => {
  const w = new ClaudeWatcher();
  const now = 1_000;
  w.handle(ev("prompt", 0, "", "a"));
  w.handle(ev("prompt", 0, "", "b"));
  assert.deepEqual(w.counts(now), { working: 2, waiting: 0 });
  w.handle(ev("notify", 500, "Claude needs your permission to use Bash", "b"));
  assert.deepEqual(w.counts(now), { working: 1, waiting: 1 });
  assert.equal(w.sessions(now)[0].key, "b", "the one waiting for you is listed first");
  assert.equal(countLabel(w.counts(now)), "1 working · 1 needs you");
  w.handle(ev("tool", 800, "", "b")); // you approved: it ran the tool
  assert.deepEqual(w.counts(now), { working: 2, waiting: 0 });
  w.handle(ev("stop", 900, "", "a"));
  w.handle(ev("end", 950, "", "b"));
  assert.deepEqual(w.counts(now), { working: 0, waiting: 0 });
  assert.equal(countLabel(w.counts(now)), "");
});

test("claude counter: the idle reminder isn't a live session; silent sessions expire", () => {
  const w = new ClaudeWatcher();
  w.handle(ev("notify", 0, "Claude is waiting for your input", "idle"));
  assert.deepEqual(w.counts(0), { working: 0, waiting: 0 });
  w.handle(ev("prompt", 0, "", "killed"));
  assert.deepEqual(w.counts(60_000), { working: 1, waiting: 0 });
  assert.deepEqual(w.counts(4 * 3600_000), { working: 0, waiting: 0 }, "no word for 3 h: dropped");
  assert.equal(countLabel({ working: 0, waiting: 2 }), "2 need you");
});

test("menu: defaults keep today's menu; saved choices win; new entries use their default", () => {
  const ids = MENU_ITEMS.map((m) => m.id);
  assert.equal(new Set(ids).size, ids.length, "unique ids");
  assert.equal(menuShows(undefined, "weather"), true);
  assert.equal(menuShows(undefined, "clipboard"), false);
  assert.equal(menuShows({ clipboard: true, weather: false }, "clipboard"), true);
  assert.equal(menuShows({ clipboard: true, weather: false }, "weather"), false);
  assert.equal(menuShows({ weather: false }, "lab"), MENU_DEFAULTS.lab, "saved before 'lab' existed");
});

test("menu: entries go in the menu, under More, or off; a lone leftover doesn't get a More of its own", () => {
  assert.equal(menuPlace({}, "copytext"), "menu");
  assert.equal(menuPlace({}, "weather"), "more", "settings saved before places existed keep today's menu");
  assert.equal(menuPlace({ menu: { weather: true }, menuFirst: { weather: true } }, "weather"), "menu");
  assert.equal(menuPlace({ menu: { copytext: false }, menuFirst: { copytext: true } }, "copytext"), "off");
  const at = (p: Record<string, "menu" | "more" | "off">) => splitMenu(Object.keys(p), (k) => p[k]);
  assert.deepEqual(at({ a: "more", b: "menu", c: "off", d: "more" }), { first: ["b"], rest: ["a", "d"] });
  assert.deepEqual(at({ a: "more", b: "menu", c: "off" }), { first: ["b", "a"], rest: [] });
});

test("menu: one you never rearranged gets shorter, one you did stays yours", () => {
  const before = { ports: true, copytext: true, phone: true, launcher: true, day: true, place: true, weather: false };
  const usual: any = { menu: { launcher: true, weather: true }, menuFirst: { ...before } };
  shorterMenu(usual);
  assert.deepEqual(usual.menuFirst, MENU_FIRST_DEFAULTS);
  assert.deepEqual(usual.menu, { weather: true });
  const own: any = { menuFirst: { ...before, weather: true } };
  shorterMenu(own);
  assert.equal(own.menuFirst.weather && own.menuFirst.phone && own.menuFirst.place, true);
  assert.equal("launcher" in own.menuFirst, false);
  const now = structuredClone(own.menuFirst); // and only once
  shorterMenu(own);
  assert.deepEqual(own.menuFirst, now);
  shorterMenu({});
});

test("the box in the menu: what fits, and in what order", () => {
  const from = { pins: [{ name: "Gmail", target: "https://mail.google.com" }], apps: [{ name: "Google Chrome", target: "chrome" }, { name: "Notepad", target: "notepad" }], ports: [], armed: "", answer: { q: "", text: "" }, told: { on: true, open: "" } };
  const kinds = (v: string, f: object = {}) => launchRows(v, { ...from, ...f }).map((r) => r.kind);
  assert.equal(launchRows("chrome", from)[0].name, "Google Chrome");
  assert.equal(kinds("merge the last two pdfs")[0], "ask");
  assert.equal(kinds("merge the last two pdfs", { told: { on: false, open: "" } }).includes("askoff"), true);
  assert.equal(kinds("12*7", { answer: { q: "12*7", text: "84" } })[0], "sum");
  assert.equal(kinds("gmail", { told: { on: true, open: "Close which?" } })[0], "ask", "his question first");
  assert.match(launchRows("merge the last two pdfs", { ...from, told: { on: true, open: "", low: true } })[0].target, /^Low on memory/, "said before Enter");
  assert.deepEqual(takenKeys([{ id: "launcher", state: "taken" }, { id: "mic", state: "on" }], () => "Ctrl+Alt+Space"), ["Ctrl+Alt+Space"]);
  assert.equal(takenLine(["Ctrl+Alt+J", "Ctrl+Alt+M"]), "Another app already uses Ctrl+Alt+J and Ctrl+Alt+M, so those don't reach me. Pick other keys?");
  assert.equal(kinds("we").includes("ask"), false, "two letters are the start of a name");
  assert.equal(kinds("no", { told: { on: true, open: "Close it?" } })[0], "ask");
  assert.deepEqual(kinds("3000"), ["info", "open"]);
  const menu = ["Weather", "News", "Copy text…", "Keep Teams green", "Snip"].map((label) => ({ label }));
  const fits = (v: string) => menuFits(v, menu).map((m) => m.label);
  assert.deepEqual(fits("teams"), ["Keep Teams green"]);
  assert.deepEqual(fits("copy text"), ["Copy text…"]);
  assert.deepEqual(fits("ew"), [], "letters inside a word aren't what you meant");
  assert.equal(isSum("12% of 80") && !isSum("2026-12-29"), true);
});

test("durations read nicely", () => {
  assert.equal(fmtDur(42_000), "42s");
  assert.equal(fmtDur(134_000), "2m 14s");
  assert.equal(fmtDur(3_900_000), "1h 5m");
});

import { WorkStateTracker } from "../src/buddy/state.ts";

test("work tracker: a restored snapshot carries on exactly; a stale one is ignored", () => {
  const a = new WorkStateTracker();
  let t = 1_000_000;
  a.fg("code", "deskbud", false, t);
  for (let i = 0; i < 2400; i++) { t += 250; a.keys(i % 3 ? 1 : 0, 0, t); if (i % 20 === 0) a.presence(0, false, false, t); if (i % 4 === 0) a.tick(t, 600, 1080); }
  const snap = JSON.parse(JSON.stringify(a.snapshot(t))); // through the store = through JSON
  const b = new WorkStateTracker();
  assert.ok(b.restore(snap, t + 5_000));
  for (let i = 0; i < 40; i++) {
    t += 1000; a.keys(2, 0, t + 5_000); b.keys(2, 0, t + 5_000);
    assert.deepEqual(b.tick(t + 5_000, 601, 1080), a.tick(t + 5_000, 601, 1080));
  }
  assert.equal(new WorkStateTracker().restore(snap, snap.at + 31 * 60_000), false, "older than 30 min");
});

import { monitorAt, neighbor, route, sameMon, type Mon } from "../src/buddy/screens.ts";

// Your real layout: 1920×1080 primary on the left, 1600×900 to its right, top-aligned.
const mon = (x: number, y: number, w: number, h: number, primary = false): Mon => ({ bounds: { x, y, w, h }, work: { x, y, w, h }, scale: 1, primary });
const A = mon(0, 0, 1920, 1080, true), B = mon(1920, 0, 1600, 900);

test("screens: side-by-side neighbours and walking routes", () => {
  assert.ok(sameMon(neighbor([A, B], A, 1), B));
  assert.equal(neighbor([A, B], A, -1), null);
  assert.ok(sameMon(neighbor([A, B], B, -1), A));
  assert.deepEqual(route([A, B], A), { kind: "walk", dir: 1, dest: B });
  assert.deepEqual(route([A, B], B, A), { kind: "walk", dir: -1, dest: A });
  assert.equal(route([A], A), null, "one screen: nowhere to go");
  assert.equal(route([A, B], A, A), null);
});

test("screens: stacked or gapped screens → hop instead of walk", () => {
  const top = mon(0, -1080, 1920, 1080);
  assert.deepEqual(route([A, top], A), { kind: "hop", dest: top });
  const far = mon(2500, 0, 1920, 1080); // gap between screens
  assert.equal(route([A, far], A)?.kind, "hop");
});

test("screens: feet just past the edge belong to the screen above them (floor steps up 180 px)", () => {
  // walking right along A's floor (y=1080): x=1925 is below B's bottom (900) — still B's column
  assert.ok(sameMon(monitorAt([A, B], 1925, 1075), B));
  assert.ok(sameMon(monitorAt([A, B], 1915, 1075), A));
  assert.ok(sameMon(monitorAt([A, B], 2500, 400), B));
});

test("update check: version comparison", async () => {
  const { isNewer, parseVersion } = await import("../src/shared/version.ts");
  assert.deepEqual(parseVersion("v1.2.3"), [1, 2, 3]);
  assert.deepEqual(parseVersion("2.0"), [2, 0, 0]);
  assert.equal(parseVersion("nightly"), null);
  assert.ok(isNewer("v1.0.10", "1.0.9"));
  assert.ok(isNewer("2.0.0", "1.99.99"));
  assert.ok(!isNewer("1.0.3", "1.0.3"));
  assert.ok(!isNewer("1.0.2", "1.0.3"));
  assert.ok(!isNewer("garbage", "1.0.0"));
  // local test builds: count up, and the real release outranks them all
  assert.ok(isNewer("1.0.8-test.2", "1.0.8-test.1"));
  assert.ok(isNewer("1.0.8", "1.0.8-test.9"));
  assert.ok(isNewer("1.0.8-test.1", "1.0.7"));
  assert.ok(!isNewer("1.0.8-test.1", "1.0.8"));
  assert.ok(!isNewer("1.0.7", "1.0.8-test.1"));
  assert.ok(isNewer("1.0.8-test.10", "1.0.8-test.9"));
});

import { standup, newDay } from "../src/services/activity.ts";

test("standup: named focus tasks get their own lines; unnamed sessions are still counted", () => {
  const d = newDay("2026-11-30");
  d.focus = 4;
  d.tasks = { "Fix login bug": { n: 2, s: 3000 }, "Write docs": { n: 1, s: 1500 } };
  const s = standup(d);
  assert.match(s, /• Fix login bug — 2 focus sessions \(50m\)/);
  assert.match(s, /• Write docs — 1 focus session \(25m\)/);
  assert.match(s, /• 1 other focus session\n/);
  assert.ok(s.indexOf("Fix login bug") < s.indexOf("Write docs"), "most focused first");
  const old = newDay("2026-11-29"); delete old.tasks; old.focus = 2; // a log from before 1.0.7
  assert.match(standup(old), /• 2 focus sessions/);
});

import { Spring } from "../src/buddy/pose.ts";

/** Reference: the old integrator with a tiny step (very close to the true solution). */
function refSpring(x: number, v: number, k: number, d: number, target: number, dt: number) {
  const n = Math.ceil(dt * 200_000), h = dt / n;
  for (let i = 0; i < n; i++) { const a = (target - x) * k - v * d; v += a * h; x += v * h; }
  return { x, v };
}

test("spring: exact step matches a fine integration for every spring in the rig, at 60 and 10 fps", () => {
  // (k, d) pairs used in the rig: underdamped, near-critical, overdamped, plus pure critical
  for (const [k, d] of [[60, 11], [220, 18], [520, 40], [95, 7], [50, 3.5], [400, 40], [100, 20]]) {
    for (const dt of [1 / 60, 0.1]) {
      const s = new Spring(0, k, d); s.v = 30;
      const x = s.step(10, dt);
      const r = refSpring(0, 30, k, d, 10, dt);
      assert.ok(Math.abs(x - r.x) < 1e-3, `k=${k} d=${d} dt=${dt}: x ${x} vs ${r.x}`);
      assert.ok(Math.abs(s.v - r.v) < 1e-2, `k=${k} d=${d} dt=${dt}: v ${s.v} vs ${r.v}`);
    }
  }
});

test("spring: frame-rate independent and stable at the 10 fps idle rate", () => {
  for (const [k, d] of [[520, 40], [60, 11], [50, 3.5]]) {
    const a = new Spring(0, k, d), b = new Spring(0, k, d);
    for (let i = 0; i < 6; i++) a.step(1, 1 / 60);
    b.step(1, 0.1);
    assert.ok(Math.abs(a.x - b.x) < 1e-9 && Math.abs(a.v - b.v) < 1e-7, `k=${k}: 6×(1/60) ${a.x} vs 1×0.1 ${b.x}`);
    const c = new Spring(0, k, d);
    for (let i = 0; i < 100; i++) c.step(5, 0.1); // 10 s at 10 fps
    assert.ok(Math.abs(c.x - 5) < 1e-3 && c.settled, `k=${k}: settles, no blow-up (${c.x})`);
  }
  const s = new Spring(0, 120, 12); s.step(Number.NaN, 0.1); assert.ok(Number.isFinite(s.x));
});

import { Inertializer, basePose, copyPose, once } from "../src/buddy/pose.ts";

test("inertialization: no jump at the switch, momentum carries over, then settles on the new pose", () => {
  // an arm swinging up at 300°/s when a new action (arm down at 0°) takes over
  const inert = new Inertializer();
  const shown = basePose();
  shown.aR1 = 60; inert.track(shown, 1 / 60);
  shown.aR1 = 65; inert.track(shown, 1 / 60); // moving +5 per frame = 300°/s
  const next = basePose(); next.aR1 = 0;
  inert.start(shown, next, 0.22 / 3);
  const out = basePose(); copyPose(out, next);
  inert.apply(out, 1 / 60);
  assert.ok(Math.abs(out.aR1 - 65) < 6, `continuous: first frame ${out.aR1} is near the last shown 65, not 0`);
  assert.ok(out.aR1 > 65, `momentum: the arm keeps rising for a moment (${out.aR1})`);
  // the arms drag a little behind the hips (overlapping action), so give them 1.5 s
  for (let i = 0; i < 90; i++) { copyPose(out, next); inert.apply(out, 1 / 60); }
  assert.ok(Math.abs(out.aR1) < 0.01 && !inert.active, `settles on the new pose (${out.aR1})`);
});

test("inertialization: joints settle in order (hips lead, the head arrives last)", () => {
  const inert = new Inertializer();
  const shown = basePose();
  shown.rot = 10; shown.aR1 = 10 + 8; shown.head = 10;
  inert.track(shown, 1 / 60); inert.track(shown, 1 / 60);
  const next = basePose(); next.rot = 0; next.head = 0;
  inert.start(shown, next, 0.1);
  const out = basePose();
  for (let i = 0; i < 9; i++) { copyPose(out, next); inert.apply(out, 1 / 60); }
  const left = (k: "rot" | "aR1" | "head") => Math.abs(out[k] - next[k]) / 10;
  assert.ok(left("rot") < left("aR1") && left("aR1") < left("head"), `rot ${left("rot")}, arm ${left("aR1")}, head ${left("head")}`);
});

test("inertialization: same result at 60 and 10 fps", () => {
  const run = (dt: number, n: number) => {
    const inert = new Inertializer(), s = basePose();
    s.head = 10; inert.track(s, 0.1); s.head = 12; inert.track(s, 0.1);
    const next = basePose(), out = basePose();
    inert.start(s, next, 0.08);
    for (let i = 0; i < n; i++) { copyPose(out, next); inert.apply(out, dt); }
    return out.head;
  };
  assert.ok(Math.abs(run(1 / 60, 6) - run(0.1, 1)) < 1e-9);
});

import { legIK, legFK, footAt, hipBob, HIP_Y0 } from "../src/buddy/legs.ts";

test("legs: IK lands the foot where asked (FK of the solved angles)", () => {
  for (const [dx, dy] of [[0, 30], [9, 28.5], [-9, 28], [5, 24], [-13, 26], [0, 20]]) {
    const [x, y] = legFK(...legIK(dx, dy));
    assert.ok(Math.hypot(x - dx, y - dy) < 0.05, `(${dx},${dy}) → (${x.toFixed(2)},${y.toFixed(2)})`);
  }
  const [a1, a2] = legIK(4, 25);
  assert.ok(a2 > 0 && a1 > 0, "knee bends forward, like the rig's walk always did");
});

test("legs: the planted foot doesn't slide, and it reaches the floor", () => {
  for (const stride of [18, 26]) { // walk, run: body travel per half cycle (rig px)
    for (const side of [0, 1] as const) {
      let minX = Infinity, maxX = -Infinity, worstGap = 0;
      for (let i = 0; i <= 400; i++) {
        const phase = (i / 400) * 4 * Math.PI;
        const [fx, fy] = footAt(phase, stride, side, 6);
        if (fy !== 0) continue; // swinging
        const bob = hipBob(phase, stride);
        // floor in hip coords: straight leg reaches 2·15 below the hip; the body dips by `bob`
        const [a1, a2] = legIK(fx, 30 - bob);
        const [x, y] = legFK(a1, a2);
        const bodyX = (phase / Math.PI) * stride; // distance-driven: `stride` per π
        minX = Math.min(minX, bodyX + x); maxX = Math.max(maxX, bodyX + x);
        worstGap = Math.max(worstGap, Math.abs(y - (30 - bob)));
      }
      // the foot is planted once per cycle at the same world spot, so within one stance it barely moves
      assert.ok(worstGap < 0.05, `stride ${stride} side ${side}: foot lifts ${worstGap.toFixed(2)} px off the floor while planted`);
      assert.ok(Number.isFinite(minX) && Number.isFinite(maxX) && HIP_Y0 === -2);
    }
    // per-stance slide: world x of the foot at stance start vs end
    for (let start = Math.PI / 2; start < 4 * Math.PI; start += 2 * Math.PI) {
      const w = (ph: number) => { const [fx] = footAt(ph, stride, 0, 6); const [x] = legFK(...legIK(fx, 30 - hipBob(ph, stride))); return (ph / Math.PI) * stride + x; };
      const slide = Math.abs(w(start + Math.PI * 0.999) - w(start));
      assert.ok(slide < 0.2, `stride ${stride}: planted foot slides ${slide.toFixed(2)} px (old gait: ~8)`);
    }
  }
});

import { Answers, InboxQueue, stepAside, type InboxItem } from "../src/services/inbox.ts";

test("inbox: one at a time in order; cancels and answers move to the next", () => {
  const q = new InboxQueue();
  const it = (id: string, kind: InboxItem["kind"] = "ask", session = ""): InboxItem => ({ id, kind, ts: 0, text: id, session });
  assert.equal(q.add(it("a")), true, "first one shows");
  assert.equal(q.add(it("b", "perm", "s1")), false, "second waits");
  assert.equal(q.add(it("a")), false, "duplicates ignored");
  assert.equal(q.add(it("b", "cancel")), false, "cancelling a waiting one doesn't change the screen");
  assert.deepEqual(q.items.map((x) => x.id), ["a"]);
  q.add(it("c", "perm", "s2"));
  assert.deepEqual([...q.permSessions()], ["s2"]);
  assert.equal(q.done("a"), true, "answering the shown one moves on");
  assert.equal(q.head?.id, "c");
  assert.equal(q.add(it("zzz", "cancel")), false, "unknown cancel is harmless");
});

test("inbox: permission requests step aside when you're away or already at the terminal", () => {
  assert.equal(stepAside({ idleMs: 3 * 60_000, locked: false, category: "browser" }), true, "away");
  assert.equal(stepAside({ idleMs: 0, locked: true, category: "browser" }), true, "locked");
  assert.equal(stepAside({ idleMs: 2_000, locked: false, category: "terminal" }), true, "typing in the terminal");
  assert.equal(stepAside({ idleMs: 2_000, locked: false, category: "code" }), true, "in the editor");
  assert.equal(stepAside({ idleMs: 2_000, locked: false, category: "teams" }), false, "busy elsewhere: ask in the bubble");
  assert.equal(stepAside({ idleMs: 60_000, locked: false, category: "code" }), false, "editor open but not looking at it");
});

import { assignDeep, DEFAULTS, migrate } from "../src/shared/settings.ts";

test("settings: an echo of our own save doesn't orphan the work-hours editor (friend's bug)", () => {
  // the panel: S loaded, Settings tab open with K = S.keep
  const S = structuredClone(DEFAULTS);
  const K = S.keep;
  K.startMin = 10 * 60;                       // change the start time → save → "settings-changed" echoes back
  assignDeep(S, structuredClone(S));          // the listener (used to be: S = s)
  K.endMin = 19 * 60;                         // then the end time
  K.days[6] = true;                           // and Saturday
  assert.equal(S.keep.startMin, 600);
  assert.equal(S.keep.endMin, 1140, "the second edit lands in what gets saved");
  assert.equal(S.keep.days[6], true);
  // a change made elsewhere (buddy menu) still arrives
  const other = structuredClone(S); other.keep.enabled = false; other.launcher = [];
  assignDeep(S, other);
  assert.equal(K.enabled, false);
  assert.deepEqual(S.launcher, []);
  // map-like entries removed elsewhere are removed here too
  const S2: any = { menu: { a: true, b: false } };
  assignDeep(S2, { menu: { a: false } });
  assert.deepEqual(S2.menu, { a: false });
});

test("claude: a session remembers its window; the one from the prompt wins", () => {
  const w = new ClaudeWatcher();
  w.handle({ ...ev("prompt", 0), win: 111 });            // you typed here
  w.handle({ ...ev("notify", 5_000, "Needs permission"), win: 222 }); // found later, maybe a different VS Code window
  assert.equal(w.windowOf("s1"), 111);
  assert.equal(w.sessions(6_000)[0].win, 111);
  w.handle({ ...ev("prompt", 9_000), win: 333 });        // a new prompt from another window: that's where it is now
  assert.equal(w.windowOf("s1"), 333);
  w.handle(ev("end", 10_000));
  assert.equal(w.windowOf("s1"), 0, "forgotten when the session ends");
  w.handle({ ...ev("notify", 0, "Needs permission", "s2"), win: 444 });
  assert.equal(w.windowOf("s2"), 444, "no prompt seen: the first window we hear of");
});

test("claude: a session keeps its id in the Claude app, for him and his helpers, until it ends", () => {
  const w = new ClaudeWatcher();
  w.handle({ ...ev("prompt", 0, "", "a"), win: 5, host: "local_aaaaaaaa" });
  w.handle({ ...ev("prompt", 1_000, "", "b"), win: 5, host: "local_bbbbbbbb" });
  w.handle(ev("pre", 2_000, "", "b"));
  assert.deepEqual(w.sessions(2_000).map((s) => s.host), ["local_aaaaaaaa", "local_bbbbbbbb"]);
  assert.deepEqual(w.helpers(2_000).map((h) => h.host), [w.lead(2_000)?.key === "a" ? "local_bbbbbbbb" : "local_aaaaaaaa"]);
  w.handle(ev("end", 3_000, "", "b"));
  assert.equal(w.hostOf("b"), undefined);
});

test("claude acted out: about to use a tool = that tool; just used one = thinking; unknown words = a tool", () => {
  const w = new ClaudeWatcher();
  w.handle(ev("prompt", 0));
  assert.equal(w.lead(0)?.act, "think", "a fresh prompt: thinking");
  w.handle({ ...ev("pre", 1_000), act: "read" });
  assert.equal(w.lead(1_000)?.act, "read");
  assert.equal(w.lead(1_000)?.actAt, 1_000);
  w.handle({ ...ev("pre", 2_000), act: "read" });
  assert.equal(w.lead(2_000)?.actAt, 1_000, "the same activity keeps its start (for 'running a long time')");
  w.handle({ ...ev("tool", 3_000), act: "read" });
  assert.equal(w.lead(3_000)?.act, "think");
  w.handle({ ...ev("pre", 4_000), act: "<script>" });
  assert.equal(w.lead(4_000)?.act, "tool");
  // permission: the pre comes first, then the prompt; he holds up "Your turn" until it moves on
  w.handle({ ...ev("pre", 5_000), act: "build" });
  w.handle(ev("notify", 5_100, "Claude needs your permission to use Bash"));
  assert.equal(w.lead(5_200)?.state, "waiting");
  // the background pre-tool hook can land late: a line older than the prompt doesn't undo "waiting"
  w.handle({ ...ev("pre", 5_050), act: "build" });
  assert.equal(w.lead(5_300)?.state, "waiting");
  w.handle({ ...ev("tool", 9_000), act: "build" });
  assert.equal(w.lead(9_000)?.state, "working");
});

test("claude helpers: he follows one session, the others get helpers; a finished helper cheers, then leaves", () => {
  const w = new ClaudeWatcher();
  w.handle(ev("prompt", 0, "", "a"));
  assert.equal(w.lead(0)?.key, "a");
  assert.deepEqual(w.helpers(0), [], "one session: he acts it out himself, no helper");
  w.handle({ ...ev("prompt", 1_000, "", "b"), project: "site" });
  w.handle({ ...ev("pre", 2_000, "", "b"), act: "test" });
  assert.equal(w.lead(2_000)?.key, "a", "sticks with the session he's on");
  assert.deepEqual(w.helpers(2_000).map((h) => [h.key, h.state, h.act, h.project]), [["b", "working", "test", "site"]]);
  // b finishes: its helper cheers for a while, then goes
  w.handle(ev("stop", 30_000, "", "b"));
  assert.deepEqual(w.helpers(31_000).map((h) => [h.key, h.state]), [["b", "done"]]);
  assert.deepEqual(w.helpers(30_000 + DONE_SHOW_MS + 1), []);
  // his own session finishes: no helper for it (he celebrates himself), and he moves to the next one
  w.handle(ev("prompt", 50_000, "", "c"));
  w.handle(ev("stop", 60_000, "", "a"));
  assert.deepEqual(w.helpers(61_000), []);
  assert.equal(w.lead(61_000)?.key, "c");
  // a new prompt for a finished helper's session brings it back to work at once
  w.handle(ev("prompt", 70_000, "", "b"));
  w.handle(ev("stop", 71_000, "", "b"));
  w.handle(ev("prompt", 72_000, "", "b"));
  assert.deepEqual(w.helpers(72_000).map((h) => [h.key, h.state]), [["b", "working"]]);
  // closed: gone everywhere
  w.handle(ev("end", 80_000, "", "b"));
  assert.deepEqual(w.helpers(80_000), []);
});

test("waiting sound: only after 2 min, only while you're elsewhere, stops when you're back", () => {
  const a = new WaitAlarm();
  a.wait("s1", 0, 111);
  assert.equal(a.decide(WAIT_SOUND_AFTER - 1000, 999, "music", false).play, "none", "not yet");
  assert.equal(a.decide(WAIT_SOUND_AFTER, 999, "music", false).play, "music", "2 min, you're in another window");
  assert.equal(a.decide(WAIT_SOUND_AFTER + 2000, 111, "music", false).play, "none", "you went to its window: answered");
  assert.equal(a.decide(WAIT_SOUND_AFTER + 4000, 999, "music", false).play, "none", "and it stays answered");
});

test("waiting sound: a chime plays once; music gives up after 3 min; off, hushed or busy again = silence", () => {
  const c = new WaitAlarm();
  c.wait("s1", 0, 111);
  assert.equal(c.decide(WAIT_SOUND_AFTER, 0, "chime", false).play, "chime");
  assert.equal(c.decide(WAIT_SOUND_AFTER + 2000, 0, "chime", false).play, "none", "once");

  const m = new WaitAlarm();
  m.wait("s1", 0, 111);
  assert.equal(m.decide(WAIT_SOUND_AFTER, 0, "music", false).play, "music");
  assert.equal(m.decide(WAIT_SOUND_AFTER + 3 * 60_000 + 1000, 0, "music", false).play, "none", "gave up");

  const h = new WaitAlarm();
  h.wait("s1", 0, 111);
  assert.equal(h.decide(WAIT_SOUND_AFTER, 0, "off", false).play, "none", "setting off");
  assert.equal(h.decide(WAIT_SOUND_AFTER, 0, "music", true).play, "none", "in a call / quiet");
  h.clear("s1");
  assert.equal(h.decide(WAIT_SOUND_AFTER * 2, 0, "music", false).play, "none", "Claude is working again");

  const k = new WaitAlarm();
  k.wait("s1", 0, 0);
  k.ack("s1");
  assert.equal(k.decide(WAIT_SOUND_AFTER, 0, "music", false).play, "none", "you clicked the bubble");
  const u = new WaitAlarm();
  u.wait("s1", 0, 0);
  assert.equal(u.decide(WAIT_SOUND_AFTER, 0, "chime", false).play, "chime", "window unknown: still nudges");
});

test("old Do not disturb becomes Quiet mode; Chattiness is folded into the mode", () => {
  const fresh = () => structuredClone(DEFAULTS);
  // DND on in Work mode: now Quiet, and switching Quiet off goes back to Work
  const a = migrate({ ...fresh(), mode: "work", dnd: true, chatter: "chatty" } as any, { dnd: true, chatter: "chatty" });
  assert.equal(a.mode, "quiet");
  assert.equal(a.modeBefore, "work");
  assert.ok(!("dnd" in a) && !("chatter" in a), "old fields are dropped");
  // DND on in Chill: back to Chill afterwards
  assert.equal(migrate({ ...fresh(), mode: "chill" } as any, { dnd: true }).modeBefore, "chill");
  // DND off: nothing changes
  const c = migrate({ ...fresh(), mode: "chill" }, { dnd: false });
  assert.equal(c.mode, "chill");
  // already Quiet: stays Quiet, remembers the default to go back to
  assert.equal(migrate({ ...fresh(), mode: "quiet" } as any, { dnd: true }).mode, "quiet");
});

test("hotkeys: pressing keys makes a hotkey, unless other apps would lose something", () => {
  const p = (code: number, mods = "ca") => comboFrom({ ctrl: mods.includes("c"), alt: mods.includes("a"), shift: mods.includes("s"), meta: mods.includes("w"), code });
  assert.deepEqual(p(77), { keys: "Ctrl+Alt+M" });
  assert.deepEqual(p(32, "cas"), { keys: "Ctrl+Alt+Shift+Space" });
  assert.deepEqual(p(120, "s"), { keys: "Shift+F9" });
  assert.deepEqual(p(18, "ca"), { holding: "Ctrl+Alt" });
  for (const bad of [p(67, "c"), p(65, "s"), p(115, "a"), p(115, "c"), p(123), p(77, "caw"), p(186), p(46)]) assert.ok("error" in bad, JSON.stringify(bad));
});

test("hotkeys: texts name the keys you have, and no two start the same", () => {
  assert.equal(new Set(HOTKEYS.map((h) => h.keys)).size, HOTKEYS.length);
  useHotkeys({ mic: "Shift+F9" });
  assert.equal(withKeys("{{mic}} and {{kbd:pin}}, {{nope}}"), "Shift+F9 and <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>T</kbd>, {{nope}}");
  useHotkeys(undefined);
  assert.equal(withKeys("{{mic}}"), "Ctrl+Alt+M");
});

test("menu's top line: the one thing worth knowing now", () => {
  const base: TopInput = { focus: null, inCall: false, micMuted: false, meeting: null, quiet: null, calendar: false, green: true, greeting: "Good morning" };
  const soon = { title: "Standup", mins: 12, at: "2:00 PM", today: true };
  const t = (o: Partial<TopInput>) => { const r = topLine({ ...base, ...o }); return `${r.title} | ${r.status}`; };
  assert.equal(t({}), "Good morning | Keeping you green");
  assert.equal(t({ calendar: true }), "Good morning | No more meetings today");
  assert.equal(t({ calendar: true, meeting: { ...soon, mins: 200 } }), "Good morning | Free until 2:00 PM");
  assert.equal(t({ calendar: true, meeting: { ...soon, mins: 1200, today: false } }), "Good morning | No more meetings today");
  assert.equal(t({ meeting: soon, quiet: "3:30 PM" }), "Standup | In 12 min, at 2:00 PM");
  assert.equal(t({ meeting: { ...soon, mins: -2 }, inCall: true }), "You're in a call | Your mic is on");
  assert.equal(t({ meeting: { ...soon, mins: 5 }, inCall: true }), "Standup | In 5 min, at 2:00 PM");
  assert.equal(t({ quiet: "" }), "Keeping quiet | Until you say so");
  assert.equal(t({ focus: { work: true, paused: false, left: "18:42" }, meeting: soon }), "Focusing | 18:42 left");
});

test("claude: answering in Claude Code itself takes the request down, other calls running beside it don't", () => {
  // the real trace of 24 Dec 2026: a question, with a build running beside it
  const call = (event: ClaudeEvent["event"], ts: number, tool: string, sub?: string): ClaudeEvent => ({ ...ev(event, ts), tool, call: `#${tool}`, sub });
  const q = new InboxQueue();
  q.add({ id: "p1", kind: "perm", ts: 2_961, session: "s1", tool: "AskUserQuestion", call: "#AskUserQuestion" });
  const w = new ClaudeWatcher();
  w.handle(ev("prompt", 0));
  const send = (e: ClaudeEvent) => { w.handle(e); return q.answered(e).map((x) => x.id); };
  assert.deepEqual(send(call("pre", 2_999, "AskUserQuestion")), [], "its own start");
  assert.deepEqual(send(call("pre", 4_823, "Bash")), [], "started along with it");
  assert.deepEqual(send(ev("notify", 8_954, "Claude needs your permission to use AskUserQuestion")), []);
  assert.ok(w.isWaiting("s1"));
  assert.deepEqual(send(call("tool", 9_090, "Bash")), []);
  assert.deepEqual(send(call("pre", 15_000, "Read", "helper")), [], "an agent's own work");
  assert.ok(w.isWaiting("s1"), "still needs you");
  assert.deepEqual(send({ ...call("tool", 19_722, "AskUserQuestion"), session: "other" }), []);
  assert.deepEqual(send(call("tool", 19_722, "AskUserQuestion")), ["p1"]);
  assert.ok(!w.isWaiting("s1"), "answered");
});

test("claude: a request that was refused goes with its next step, or when the turn ends", () => {
  const p = (sub?: string): InboxItem => ({ id: "p", kind: "perm", ts: 1_000, session: "s1", call: "#x", sub });
  const by = (it: InboxItem, e: ClaudeEvent) => { const q = new InboxQueue(); q.add(it); return q.answered(e).length === 1; };
  assert.ok(by(p(), ev("pre", 9_000)));
  assert.ok(by(p(), ev("stop", 2_000)) && by(p(), ev("prompt", 2_000)) && by(p(), ev("end", 2_000)));
  assert.ok(!by(p("a1"), ev("stop", 2_000)), "an agent in the background still waits");
  assert.ok(by(p("a1"), { ...ev("pre", 9_000), sub: "a1" }));
  assert.ok(!by(p(), ev("prompt", 500)), "from before it asked");
  const q = new InboxQueue();
  q.add({ ...p(), id: "a" }); q.add({ ...p(), id: "b" });
  assert.deepEqual(q.answered({ ...ev("tool", 5_000), call: "#x" }).map((x) => x.id), ["a"], "one run answers one request");
  // the window rule: only when it's the only session there
  const w = new ClaudeWatcher();
  w.handle({ ...ev("prompt", 0), win: 7 });
  assert.ok(w.aloneIn(7, "s1"));
  w.handle({ ...ev("prompt", 0, "", "s2"), win: 7 });
  assert.ok(!w.aloneIn(7, "s1"));
});

test("Claude's questions: one after the other, and only whole answers go back", () => {
  const a = new Answers([
    { ask: "Which framework?", options: [{ label: "React" }, { label: "Vue" }] },
    { ask: "Which tests?", options: [{ label: "Unit" }, { label: "E2E" }, { label: "None" }], many: true },
  ]);
  a.pick(7);
  assert.equal(a.said.length, 0, "no such choice");
  assert.equal(a.done(), false);
  a.pick(1);
  assert.equal(a.now!.ask, "Which tests?");
  assert.equal(a.done(), false, "nothing picked yet");
  a.pick(2); a.pick(1); a.pick(0); a.pick(2);
  assert.equal(a.result, undefined);
  assert.equal(a.done(), true);
  assert.equal(a.result, 'answers:{"Which framework?":"Vue","Which tests?":"Unit, E2E"}');
  a.pick(0);
  assert.equal(a.said.length, 2, "a late click changes nothing");
});

test("once fires on exactly one frame at any frame rate", () => {
  for (const fps of [120, 60, 30, 20, 10]) {
    const dt = 1 / fps; let n = 0;
    for (let i = 1; i <= fps * 2; i++) if (once(i * dt, dt, 0.61)) n++;
    assert.equal(n, 1, `${fps} fps`);
  }
});
