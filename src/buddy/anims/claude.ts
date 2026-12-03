// Claude Code at work, acted out: while a session works he does what it's doing (reads a book while
// it reads files, types while it edits, hammers while it builds, shakes a flask while tests run…),
// and holds up "Your turn" while it waits for you. One glance tells you busy, stuck or waiting.
// The brain plays "claudeWork" with a getter for the session he follows (brain.ts claudeShown);
// the action ends itself when that changes, and the brain starts the next one, so poses blend.
import type { Buddy, Action, Fps } from "../buddy";
import type { Pose } from "../pose";
import type { Act } from "../../services/claude";
import { easeInOut, rand, seg } from "../pose";
import { holdFront, holdSign, sit, typing, handToMouth, gait } from "./util";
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
    if (every(t, dt, 4.5, 1.5)) { const hc = b.headPos(); b.fx.emit("bulb", hc.x + 34, hc.y - 108, { vy: -10, life: 1.1, s: 1 }); }
  } },
  // reading files: sits with a book, eyes running along the lines, a page turns now and then
  read: { look: 0, pose(_b, t, _dt, p) {
    sit(p, t, 0.3);
    holdFront(p);
    p.propR = "book";
    p.lookY = 0.5; p.pupilY = 0.9; p.head = 6;
    p.pupilX = Math.sin(t * 2.2) * 0.7;
    const k = t % 4;
    if (k > 3.3) p.aL1 = -48 + Math.sin(((k - 3.3) / 0.7) * Math.PI) * 40;
    p.mouth = "o";
  } },
  // searching: a magnifying glass held out, sweeping slowly from side to side
  search: { look: 0, pose(b, t, dt, p) {
    p.propR = "magnifier";
    const sweep = Math.sin(t * 1.1);
    p.aR1 = 58 + sweep * 14; p.aR2 = 18;
    p.aL1 = 10; p.aL2 = 20;
    p.torso = 7; p.head = 6 + sweep * 3;
    p.pupilX = sweep * 0.8; p.pupilY = 0.4; p.lookY = 0.2;
    p.eyeMode = "wide"; p.mouth = "o";
    if (every(t, dt, 3.8, 2)) b.fx.emit("spark", CX + b.facing * 70, GROUND - 92, { vy: -20, life: 0.6, s: 0.6 });
  } },
  // editing code: sits at the laptop, typing fast, tongue out when it's going well
  edit: { look: 0, scene: "laptop", pose(b, t, dt, p) {
    sit(p, t, 0.08);
    typing(p, t, 1.25);
    p.mouth = t % 7 < 0.9 ? "tongue" : "flat";
    if (t % 9 > 8.2) { p.lookY = 0; p.pupilY = 0; p.head = 0; } // a glance up at the screen
    if (every(t, dt, 3.1)) b.fx.emit("spark", CX + rand(-50, 50), GROUND - 70, { vy: -30, life: 0.9, s: 0.6, wob: 10 });
  } },
  // a to-do list: paper in one hand, pencil ticking things off with the other
  plan: { look: 0, pose(b, t, dt, p) {
    p.propR = "paper"; p.propL = "pencil";
    p.aR1 = 64; p.aR2 = 66;
    const tick = Math.max(0, Math.sin(t * 7)) * (t % 2.4 < 1.2 ? 1 : 0.2);
    p.aL1 = -36; p.aL2 = -64 + tick * 10;
    p.head = 9; p.lookY = 0.45; p.pupilY = 0.8; p.pupilX = 0.4;
    p.mouth = "flat";
    if (every(t, dt, 2.4, 1.1)) b.fx.emit("spark", CX + b.facing * 24, GROUND - 64, { vy: -16, life: 0.5, s: 0.5 });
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
    const k = t % 5 < 1.6 ? Math.sin(((t % 5) / 1.6) * Math.PI) : 0;
    p.aR1 = 50 + 30 * k + Math.sin(t * 9) * 16 * k; p.aR2 = 40;
    p.eyeMode = k > 0.2 ? "happy" : "normal"; p.mouth = k > 0.2 ? "grin" : "smile";
    if (k > 0.3 && every(t, dt, 0.14)) b.fx.emit("star", CX + b.facing * 60 + rand(-15, 15), GROUND - 150 + rand(-20, 20), { vx: rand(-40, 40), vy: rand(-50, 0), life: 0.7, vr: 300, s: 0.55 });
  } },
  // tests: holds up a flask and peers at it; a little shake now and then, bubbles rising
  test: { look: 0, fps: "mid", pose(b, t, dt, p) {
    p.propR = "flask";
    const shake = t % 4 < 1 ? Math.sin(t * 26) * 7 : 0;
    p.aR1 = -40 + shake; p.aR2 = -70;
    p.aL1 = -20; p.aL2 = -60;
    p.head = 4; p.pupilX = 0.5; p.pupilY = 0.2; p.eyeMode = t % 4 < 1 ? "squint" : "normal"; p.mouth = "o";
    if (every(t, dt, 0.45)) b.fx.emit("drop", CX + b.facing * 18 + rand(-4, 4), GROUND - 118, { vy: -45, g: 0, life: 0.8, s: 0.45, wob: 8 });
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
      const h = b.handPos("R");
      for (let i = 0; i < 3; i++) b.fx.emit("spark", h.x + b.facing * 26 + rand(-6, 6), h.y - 6, { vx: rand(-60, 60), vy: rand(-110, -60), g: 260, life: 0.5, s: 0.55 });
    }
  } },
  // installing packages: carries a box in, bouncing on the spot
  install: { look: 0.3, fps: "mid", pose(b, t, dt, p) {
    holdFront(p); p.propR = "box";
    gait(p, t * 6, 0.5);
    p.aL1 = -40; p.aL2 = -62; p.aR1 = -40; p.aR2 = -62; // hug the box, whatever the legs do
    p.y = -Math.abs(Math.sin(t * 6)) * 2.5;
    p.eyeMode = "happy"; p.mouth = "smile";
    if (every(t, dt, 2.2)) b.fx.emit("dust", CX + rand(-30, 30), GROUND - 4, { vy: -10, life: 0.6, s: 0.7 });
  } },
  // git: files a folder away, a satisfied nod
  git: { look: 0.3, pose(b, t, dt, p) {
    p.propR = "folder";
    const k = t % 3.2 < 0.6 ? Math.sin((t % 3.2) / 0.6 * Math.PI) : 0;
    p.aR1 = 46 + 20 * k; p.aR2 = 30; p.aL1 = 8; p.aL2 = 6;
    p.head = 3 + 6 * k; p.mouth = "smile";
    if (every(t, dt, 3.2, 0.3)) b.fx.emit("star", CX + b.facing * 50, GROUND - 110, { vy: -20, life: 0.7, s: 0.5 });
  } },
  // a command running: watches a little terminal, tapping his foot
  run: { look: 0, pose(_b, t, _dt, p) {
    holdFront(p); p.propR = "terminal";
    p.lR2 = Math.max(0, Math.sin(t * 5)) * 12;
    p.head = 5; p.lookY = 0.35; p.pupilY = 0.7;
    p.mouth = "flat";
  } },
  // some other tool (an MCP server…): turns a wrench
  tool: { look: 0, fps: "mid", pose(_b, t, _dt, p) {
    p.propR = "wrench";
    p.aR1 = 40 + Math.sin(t * 6) * 22; p.aR2 = 50 + Math.cos(t * 6) * 12;
    p.aL1 = 14; p.aL2 = 10;
    p.head = 5; p.pupilX = 0.6; p.mouth = "tongue";
  } },
  // waiting for you: holds up "Your turn", looks at you, taps his foot; a little hop now and then
  wait: { look: 1, scene: "sign", pose(b, t, _dt, p) {
    b.rig.setSceneText("Your turn");
    holdSign(p, Math.sin(t * 2) * 2);
    p.lR2 = Math.max(0, Math.sin(t * 4)) * 10;
    const hop = t % 7 > 6.5 ? Math.sin(((t % 7) - 6.5) / 0.5 * Math.PI) : 0;
    p.y = -hop * 10;
    p.mouth = hop > 0 ? "open" : "smile"; p.lookY = -0.05;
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
          b.fx.emit("sweat", CX + rand(-50, 50), rand(150, 190), { vy: 20, g: 200, life: 0.9 });
      },
    };
  });
}
