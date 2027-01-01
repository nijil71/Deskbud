// Claude Code at work, acted out: while a session works he does what it's doing (reads a book while
// it reads files, types while it edits, hammers while it builds, shakes a flask while tests run…),
// and holds up "Your turn" while it waits for you. One glance tells you busy, stuck or waiting.
// The brain plays "claudeWork" with a getter for the session he follows (brain.ts claudeShown);
// the action ends itself when that changes, and the brain starts the next one, so poses blend.
import type { CharacterState } from "../../shared/character-state.ts";
import type { Buddy, Action, Fps } from "../buddy";
import type { Pose } from "../pose";
import type { Act } from "../../services/claude";
import { easeInOut, env, leave, rand, seg, snapIn } from "../pose";
import { holdFront, hop, picket, sit, sweatDrop, typing, handToMouth, gait } from "./util";
import { CX, GROUND } from "../rig";

/** What the action reads each frame: the session's activity, or null when he should stop. */
export interface ClaudeNow { key: string; state: "working" | "waiting"; act: Act; actAt: number }

/** A pose stays on at least this long, so a burst of quick tool calls doesn't make him flicker. */
export const MIN_HOLD = 3.5;
/** A build / test / command running longer than this makes him sweat a little. */
const LONG_RUN_MS = 90_000;

const every = (t: number, dt: number, period: number, offset = 0) =>
  Math.floor((t - offset) / period) !== Math.floor((t - offset - dt) / period) && t > offset;

type Shown = Act | "wait";
interface Style {
  fps?: Fps;
  scene?: string;
  /** how much he follows the cursor with his eyes (0 = his eyes are on his work) */
  look: number;
  pose(b: Buddy, t: number, dt: number, p: Pose, s: ClaudeNow): void;
}

const STYLES: Record<Shown, Style> = {
  // between tools: hand on chin, eyes up, a light bulb now and then
  think: { look: 0, pose(b, t, dt, p) {
    handToMouth(p, "R", 0.85);
    p.aL1 = -50; p.aL2 = -80;
    p.pupilY = -0.9; p.pupilX = 0.5 + Math.sin(t * 0.7) * 0.4; p.lookY = -0.3; p.head = -5;
    p.mouth = "flat";
    if (every(t, dt, 4.5, 1.5)) { const hc = b.headPos(); b.fx.emit("bulb", hc.x + 84, hc.y - 84, { vy: -10, life: 1.2, s: 1.4 }); }
  } },
  // reading files: sits with a book, eyes running along the lines, a page turns now and then
  read: { look: 0, pose(_b, t, _dt, p) {
    sit(p, t, 0.3);
    holdFront(p);
    p.propR = "book";
    p.lookY = 0.5; p.pupilY = 0.9; p.head = 6;
    p.pupilX = Math.sin(t * 2.2) * 0.7;
    const k = t % 4;
    if (k > 3.3) p.aL1 = -30 + Math.sin(((k - 3.3) / 0.7) * Math.PI) * 40;
    p.mouth = "o";
  } },
  // searching: a magnifying glass up to one eye (a very big eye), looking here, then there, then closer
  search: { look: 0, pose(b, t, dt, p) {
    const up = snapIn(seg(t, 0.1, 0.5)), on = up > 0.6;
    p.propR = on ? "" : "magnifier"; if (on) p.hat = "magnifier";
    // each look stops and holds; the eyes get there first, the head follows
    const spots = [0.8, -0.6, 0.3, -0.9, 0.6], n = Math.floor(t / 1.7), c = t % 1.7, from = spots[(n + 4) % 5], to = spots[n % 5];
    const eye = from + (to - from) * snapIn(seg(c, 0, 0.12)), head = from + (to - from) * snapIn(seg(c, 0.08, 0.5));
    const closer = n % 3 === 2 ? env(c, 0.6, 0.8, 1.35, 1.6) : 0;
    p.aR1 = 8 + 72 * up; p.aR2 = 6 + 24 * up; // on the handle
    p.aL1 = 20; p.aL2 = -60;
    p.torso = 4 + 5 * closer; p.head = 2 + head * 4 + 3 * closer; p.lookX = head * 0.5;
    p.pupilX = eye * 0.9; p.pupilY = 0.35; p.lookY = 0.15;
    p.mouth = closer > 0.5 ? "open" : "o";
    b.rig.svg.querySelector(".mag-eye")?.setAttribute("transform", `translate(${(eye * 8).toFixed(1)},${(2 + 3 * closer).toFixed(1)})`);
    if (every(t, dt, 5.1, 4.2)) b.fx.emit("spark2", CX + b.facing * 96, GROUND - 160, { vy: -20, life: 0.6, s: 0.9 });
  } },
  // editing code: sits at the laptop, typing fast, tongue out when it's going well
  edit: { look: 0, scene: "laptop", pose(b, t, dt, p) {
    sit(p, t, 0.08);
    typing(p, t, 1.25);
    p.mouth = t % 7 < 0.9 ? "tongue" : "flat";
    if (t % 9 > 8.2) { p.lookY = 0; p.pupilY = 0; p.head = 0; } // a glance up at the screen
    if (every(t, dt, 3.1)) b.fx.emit("spark2", CX + (Math.random() < 0.5 ? -92 : 92), GROUND - 100, { vy: -30, life: 0.9, s: 0.7, wob: 10 });
  } },
  // a to-do list: paper in one hand, pencil ticking things off with the other
  plan: { look: 0, pose(b, t, dt, p) {
    // reads down the list, thinks (eyes up), then ticks one off with a flourish and a nod
    p.propL = "paper"; p.propR = "pencil";
    const c = t % 3.2, muse = env(c, 0.9, 1.05, 1.7, 1.85), tick = env(c, 2.0, 2.12, 2.16, 2.3), done = env(c, 2.2, 2.34, 2.7, 3.0);
    p.aL1 = -24; p.aL2 = -62;
    p.aR1 = -12 - 8 * tick + 34 * done; p.aR2 = -46 - 14 * tick + 24 * done;
    p.head = 8 - 12 * muse + 4 * tick; p.lookY = 0.45 - 0.6 * muse; p.pupilY = 0.85 - 1.5 * muse; p.pupilX = -0.3 + 0.8 * muse;
    p.mouth = done > 0.4 ? "smile" : "flat";
    if (every(t, dt, 3.2, 2.2)) b.fx.emit("spark2", CX + b.facing * 52, GROUND - 40, { vx: b.facing * 16, vy: -22, life: 0.5, s: 0.7 });
  } },
  // reading the web: scrolling on his phone
  web: { look: 0, pose(_b, t, _dt, p) {
    holdFront(p); p.aL1 = 8; p.aL2 = 6;
    p.propR = "phone";
    p.aR2 += Math.max(0, Math.sin(t * 5)) * 5; // thumb flicks
    p.pupilY = 0.8; p.lookY = 0.4; p.head = 6;
    p.mouth = t % 6 < 3 ? "o" : "flat";
  } },
  // handing work to a sub-agent: a flourish of the wand every few seconds
  agent: { look: 0.3, fps: "mid", pose(b, t, dt, p) {
    p.propR = "wand";
    // cock it back, whip it over, hold ("off you go"), and a satisfied rest
    const c = t % 4.2, cock = env(c, 0.2, 0.42, 0.5, 0.62), k = env(c, 0.5, 0.64, 1.7, 2.1);
    p.aR1 = 44 - 26 * cock + 46 * k; p.aR2 = 34 + 30 * cock - 20 * k;
    p.aL1 = 10 + 30 * k; p.aL2 = 6 - 60 * k; p.torso = -3 * cock + 4 * k; p.head = -3 * cock + 4 * k;
    p.eyeMode = k > 0.2 ? "happy" : "normal"; p.mouth = k > 0.2 ? "grin" : "smile";
    const tip = b.handPos("R", 32);
    if (k > 0.3 && c < 1.5 && every(t, dt, 0.12)) b.fx.emit("star", tip.x + rand(-5, 5), tip.y + rand(-5, 5), { vx: rand(-40, 40), vy: rand(-50, 0), life: 0.7, vr: 300, s: 0.55 });
  } },
  // tests: holds up a flask and peers at it; a little shake now and then, bubbles rising
  test: { look: 0, fps: "mid", pose(b, t, dt, p) {
    p.propR = "flask";
    // held under his chin with both hands: a shake, then he peers in and waits, eyebrows up, then "ooh"
    const c = t % 4, on = c < 0.9, shake = on ? Math.sin(t * 26) * 8 : 0, peer = env(c, 1.0, 1.25, 2.6, 2.9), ooh = env(c, 2.8, 2.95, 3.4, 3.7);
    p.aR1 = -14 + shake; p.aR2 = -60;
    p.aL1 = -20 + shake; p.aL2 = -58;
    p.head = 3 + 6 * peer - 6 * ooh; p.torso = 4 * peer - 2 * ooh; p.headY = 2 * peer;
    p.lookY = 0.4 * peer; p.pupilY = 0.9 - 0.9 * ooh; p.eyeMode = on ? "squint" : ooh > 0.5 ? "wide" : "normal"; p.mouth = on ? "flat" : ooh > 0.5 ? "open" : "o";
    if (every(t, dt, on ? 0.15 : 0.5)) { const h = b.handPos("R"); b.fx.emit("dust", h.x + b.facing * 24 + rand(-5, 5), h.y - 30, { vx: b.facing * 14, vy: -40, life: 0.8, s: 0.4, s1: 0.9, wob: 12 }); }
  } },
  // building: hammering away; sparks on every hit
  build: { look: 0, fps: "mid", pose(b, t, dt, p) {
    p.propR = "hammer";
    const k = (t % 0.8) / 0.8;
    const up = k < 0.55 ? easeInOut(k / 0.55) : 1 - easeInOut(seg(k, 0.55, 0.7));
    p.aR1 = -30 + 100 * up; p.aR2 = 40 - 30 * up;
    p.aL1 = 20; p.aL2 = 10;
    p.torso = 4 + 6 * (1 - up); p.sy = 1 - 0.03 * (1 - up);
    p.head = 7; p.lookY = 0.4; p.pupilY = 0.8; p.pupilX = 0.6;
    p.eyeMode = up < 0.3 ? "squint" : "normal"; p.mouth = up < 0.3 ? "grin" : "flat";
    // sparks fly up off the hammer head on each hit
    if (every(t, dt, 0.8, 0.6)) {
      const h = b.handPos("R", 34);
      for (let i = 0; i < 4; i++) b.fx.emit("spark2", h.x + rand(-6, 6), h.y - 6, { vx: rand(-60, 60), vy: rand(-110, -60), g: 260, life: 0.5, s: 0.6 });
    }
  } },
  // installing packages: carries a box in, bouncing on the spot
  install: { look: 0.3, fps: "mid", pose(b, t, dt, p) {
    holdFront(p); p.propR = "box";
    gait(p, t * 6, 0.5);
    holdFront(p); // hug the box, whatever the legs do
    p.y = -Math.abs(Math.sin(t * 6)) * 2.5; p.rot = Math.sin(t * 6) * 2.5; p.head = -Math.sin(t * 6 - 0.6) * 4;
    p.eyeMode = "happy"; p.mouth = "smile";
    if (every(t, dt, 2.2)) b.fx.emit("dust", CX + rand(-30, 30), GROUND - 4, { vy: -10, life: 0.6, s: 0.7 });
  } },
  // git: files a folder away, a satisfied nod
  git: { look: 0.3, pose(b, t, dt, p) {
    p.propR = "folder";
    // the other hand slips a page into the folder, pats it shut, and he nods
    const c = t % 3.6, page = env(c, 0.4, 0.6, 0.85, 1.1), pat = env(c, 1.15, 1.23, 1.27, 1.4) + env(c, 1.45, 1.53, 1.57, 1.72), nod = env(c, 1.9, 2.05, 2.1, 2.35);
    p.aR1 = 30; p.aR2 = 26;
    p.aL1 = 8 + 40 * page - 60 * (pat + (c > 1.1 && c < 1.75 ? 0.4 : 0)); p.aL2 = 6 + 10 * page - 40 * pat;
    p.propL = page > 0.3 ? "paper" : "";
    p.torso = 3 * pat; p.pupilX = 0.7 * (1 - nod); p.pupilY = 0.7 * (1 - nod); p.lookY = 0.2;
    p.head = 5 + 7 * nod; p.mouth = "smile";
    if (every(t, dt, 3.6, 2.0)) b.fx.emit("star", CX + b.facing * 96, GROUND - 120, { vy: -24, life: 0.7, s: 0.9 });
  } },
  // a command running: watches a little terminal, tapping his foot
  run: { look: 0, pose(_b, t, _dt, p) {
    holdFront(p); p.propR = "terminal";
    p.lR2 = Math.max(0, Math.sin(t * 5)) * 16; p.lR1 = Math.max(0, Math.sin(t * 5)) * 6;
    // reads the lines as they come, leans in at one of them, then a glance up while it runs
    const c = t % 5, lean = env(c, 1.6, 1.85, 2.8, 3.1), up = env(c, 3.6, 3.7, 4.4, 4.5);
    p.head = 5 + 4 * lean - 7 * up; p.torso = 4 * lean; p.lookY = 0.35 - 0.4 * up; p.pupilY = 0.8 - 0.9 * up; p.pupilX = up > 0.5 ? 0.6 : Math.floor(t * 3) % 3 * 0.4 - 0.4;
    p.mouth = lean > 0.5 ? "o" : "flat";
  } },
  // some other tool (an MCP server…): turns a wrench
  tool: { look: 0, fps: "mid", pose(_b, t, _dt, p) {
    p.propR = "wrench";
    // ratchets: a hard pull (the whole body goes with it), a quick reset; every third one he checks it
    const c = t % 0.9, pull = c < 0.5 ? snapIn(seg(c, 0.05, 0.4)) : 1 - leave(seg(c, 0.55, 0.85)), n = Math.floor(t / 0.9) % 4;
    p.aR1 = 74 - 48 * pull; p.aR2 = 44 - 18 * pull;
    p.aL1 = 20; p.aL2 = -60;
    p.torso = 7 * pull; p.head = 3 + 5 * pull; p.sy = 1 - 0.02 * pull; p.pupilX = 0.8; p.pupilY = 0.3 + 0.5 * pull;
    p.eyeMode = pull > 0.5 && c < 0.5 && n !== 3 ? "squint" : "normal"; p.mouth = "tongue";
  } },
  // waiting for you: holds up "Your turn", looks at you, taps his foot; a little hop now and then
  wait: { look: 1, pose(b, t, _dt, p) {
    b.rig.setSceneText("Your turn");
    picket(p, t);
    p.lR2 = Math.max(0, Math.sin(t * 4)) * 10;
    const up = t % 7 > 6 ? hop(p, t % 7, 6.3, 0.34, 14) : 0;
    p.mouth = up > 0 ? "open" : "smile"; p.lookY = -0.05;
  } },
};

/** Which pose a session shows. */
export const shownFor = (s: ClaudeNow): Shown => (s.state === "waiting" ? "wait" : s.act);

export function registerClaude(b: Buddy) {
  b.register("claudeWork", (a: { get: () => ClaudeNow | null }): Action => {
    const first = a.get();
    const shown: Shown = first ? shownFor(first) : "think";
    const st = STYLES[shown];
    const key = first?.key ?? "";
    let last = first;
    return {
      characterState: (shown === "wait" ? "permission" : shown === "think" ? "thinking" : "working") satisfies CharacterState,
      name: "claudeWork", dur: Infinity, fps: st.fps ?? "idle", priority: 1, blend: 0.4,
      noLook: st.look === 0, lookWeight: st.look, scene: st.scene,
      update(b, t, dt, p) {
        const now = a.get();
        if (!now) return true; // nothing to act out (or something more important came up)
        // a new activity: hold this pose a moment first, except "your turn", which can't wait
        if (now.key !== key || shownFor(now) !== shown) { if (t > MIN_HOLD || shownFor(now) === "wait") return true; }
        else last = now;
        st.pose(b, t, dt, p, last!);
        if (shown !== "wait" && (shown === "build" || shown === "test" || shown === "run" || shown === "install")
          && Date.now() - last!.actAt > LONG_RUN_MS && every(t, dt, 1.3))
          sweatDrop(b);
      },
    };
  });
}
