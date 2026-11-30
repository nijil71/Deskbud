// Dev-only animation benchmark: runs the real buddy (rig, actions, frame scheduler) in a headless
// browser and measures frame pacing, per-frame cost and window moves. Driven by scripts/bench.mjs.
import { calls, setMonitors } from "./tauri-stub";
import { walkAcross } from "../buddy/cross";
import { repairPlan, movingOnPurpose } from "../buddy/repair";
import { legFK } from "../buddy/legs";

/** each foot's position in world rig px per frame: x along the floor, y height (bigger = lower) */
const feet: { x: number[]; y: number[] }[] = [];
import "../style.css";
import { Buddy } from "../buddy/buddy";
import { registerCore } from "../buddy/anims/core";
import { registerLife } from "../buddy/anims/life";
import { registerWork } from "../buddy/anims/work";
import { registerPlay } from "../buddy/anims/play";

const shown: number[] = [];
/** limb angles + action each frame, to see what happens to motion when one action interrupts another */
const limbs: { act: string; v: number[]; t: number; sy: number }[] = [];
const LIMBS = ["aL1", "aL2", "aR1", "aR2", "head", "torso"] as const;
let stageX = 0;

interface Frame { interval: number; cost: number; target: number; at?: number; act?: string }

const q = (xs: number[], p: number) => { const s = [...xs].sort((a, b) => a - b); return s.length ? s[Math.min(s.length - 1, Math.floor(p * s.length))] : 0; };
const mean = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / Math.max(1, xs.length);
const sd = (xs: number[]) => { const m = mean(xs); return Math.sqrt(mean(xs.map((x) => (x - m) ** 2))); };
const r2 = (x: number) => Math.round(x * 100) / 100;
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function summarize(frames: Frame[]) {
  const fr = frames.slice(2); // skip the start-up frames
  const iv = fr.map((f) => f.interval);
  const target = frames.length ? frames[frames.length - 1].target : 0;
  const cost = frames.map((f) => f.cost);
  // each frame against the tier it was scheduled for (tiers change while blending)
  const off = fr.filter((f, i) => i > 0 && fr[i - 1].target === f.target && Math.abs(f.interval - 1000 / f.target) > (1000 / f.target) * 0.2);
  return {
    frames: iv.length,
    targetFps: target,
    fps: r2(1000 / Math.max(1e-6, mean(iv))),
    intervalP50: r2(q(iv, 0.5)), intervalP95: r2(q(iv, 0.95)), intervalMax: r2(Math.max(0, ...iv)),
    intervalSd: r2(sd(iv)),
    // frames whose spacing is more than 20 % off the tier's ideal spacing: visible unevenness
    unevenPct: r2((100 * off.length) / Math.max(1, iv.length)),
    costMean: r2(mean(cost)), costP95: r2(q(cost, 0.95)), costMax: r2(Math.max(0, ...cost)),
    worst: fr.filter((f) => f.interval > 2.5 * (1000 / f.target)).map((f) => `${Math.round(f.interval)}ms@${f.at}ms(${f.act},${f.target})`).slice(0, 6).join(" "),
  };
}

/** Window moves recorded through the stub: x positions in order. */
function moves(since: number) {
  return calls.filter((c) => c.t >= since && c.cmd === "plugin:window|set_position").map((c) => {
    const m = JSON.stringify(c.args).match(/"x":(-?\d+(?:\.\d+)?)/);
    return { t: c.t, x: m ? +m[1] : NaN };
  });
}

async function scenario(b: Buddy, name: string, ms: number, start: () => void) {
  const frames: Frame[] = [];
  b.probe = (interval, cost, target) => frames.push({ interval, cost, target, at: Math.round(performance.now() - t0), act: b.actionName });
  const t0 = performance.now();
  start();
  await sleep(ms);
  b.probe = undefined;
  const out: any = { name, ...summarize(frames) };
  // where he's actually shown each frame (window position + offset inside it): how even are the steps?
  const steps = shown.slice(1).map((x, i) => Math.abs(x - shown[i])).filter((d) => d > 0.01);
  if (steps.length > 10) out.motionJitterPct = r2((100 * sd(steps)) / mean(steps));
  shown.length = 0;
  // velocity jump at action switches: how much each limb's velocity changes on the first frame of
  // the new action, relative to how fast the limbs were moving. ~100 % = motion stops dead.
  const jumps: number[] = [];
  for (let i = 2; i < limbs.length; i++) {
    if (limbs[i].act === limbs[i - 1].act) continue;
    const vel = (a: number, c: number) => LIMBS.map((_, k) => (limbs[c].v[k] - limbs[a].v[k]) / Math.max(1e-3, (limbs[c].t - limbs[a].t) / 1000));
    const before = vel(i - 2, i - 1), after = vel(i - 1, i);
    const speed = before.reduce((n, v) => n + Math.abs(v), 0);
    if (speed > 40) { jumps.push(before.reduce((n, v, k) => n + Math.abs(after[k] - v), 0) / speed); (out.detail ??= []).push(`${limbs[i - 1].act}→${limbs[i].act} before=${before.map(Math.round)} after=${after.map(Math.round)}`); }
  }
  if (jumps.length) { out.velocityJumpPct = r2(100 * mean(jumps)); out.switches = jumps.length; }
  // foot slide while planted: for each run of frames where a foot is the lower one (on the floor),
  // how far it moves along the floor. 0 = truly planted.
  const slides: number[] = [];
  for (let i = 0, start = -1, side = -1; i <= feet.length; i++) {
    const low = i < feet.length ? (feet[i].y[0] >= feet[i].y[1] ? 0 : 1) : -1;
    if (low !== side) {
      if (side >= 0 && i - start >= 4) {
        const xs = feet.slice(start + 1, i - 1).map((f) => f.x[side]); // skip the hand-over frames
        if (xs.length >= 2) slides.push(Math.max(...xs) - Math.min(...xs));
      }
      side = low; start = i;
    }
  }
  if (slides.length > 3) out.footSlidePx = r2(mean(slides));
  // pops inside an action: the biggest single-frame change of body stretch and of an upper arm
  const inJump = limbs.filter((l) => l.act === "jumpTo");
  if (inJump.length > 5) {
    let dsy = 0, darm = 0;
    for (let i = 1; i < inJump.length; i++) {
      dsy = Math.max(dsy, Math.abs(inJump[i].sy - inJump[i - 1].sy));
      darm = Math.max(darm, Math.abs(inJump[i].v[0] - inJump[i - 1].v[0]));
    }
    out.maxStretchStep = r2(dsy); out.maxArmStepDeg = r2(darm);
  }
  limbs.length = 0;
  feet.length = 0;
  const mv = moves(t0);
  if (mv.length) {
    const dx = mv.slice(1).map((m, i) => Math.abs(m.x - mv[i].x));
    out.windowMovesPerSec = r2(mv.length / (ms / 1000));
    out.moveDxHist = { "1px": dx.filter((d) => d === 1).length, "2px": dx.filter((d) => d === 2).length, "3+px": dx.filter((d) => d >= 3).length };
    // movement frames where the rounded window position didn't change: the stutter of whole-pixel moves
    out.frameMovePct = r2((100 * mv.length) / Math.max(1, out.frames));
  }
  return out;
}

/** Walk from a 125 % 1920×1080 screen to a 100 % 1600×900 one on its right (the layout where he
 *  used to get stuck "cut in half"). Passes when the window always covers exactly one screen,
 *  never both, and he ends fully on the second screen, standing on its floor. */
async function crossing(b: Buddy) {
  const A = { bounds: { x: 0, y: 0, w: 1920, h: 1080 }, work: { x: 0, y: 0, w: 1920, h: 1080 }, scale: 1.25, primary: true };
  const B = { bounds: { x: 1920, y: 0, w: 1600, h: 900 }, work: { x: 1920, y: 0, w: 1600, h: 900 }, scale: 1, primary: false };
  setMonitors([A, B]);
  const w = b.world;
  await w.refreshMonitors();
  w.stageMode = true;
  w.fx = 1500; w.fy = 1080; w.surface = { kind: "floor" };
  w.applyPosition(true);
  await sleep(300);
  const t0 = performance.now();
  // the app's window-repair check runs every 2 s; run it every frame here: it must never decide
  // he's lost mid-crossing (it did once, and sent him back to screen 1)
  let rehomes = 0;
  const check = setInterval(() => {
    const plan = repairPlan({
      actualSize: { w: w.winRect.w, h: w.winRect.h }, wantSize: { w: w.winRect.w, h: w.winRect.h },
      actualPos: { x: w.winRect.x, y: w.winRect.y }, wantPos: { x: w.winRect.x, y: w.winRect.y },
      feet: { x: w.fx, y: w.fy }, monitors: w.monitors.map((m) => m.bounds),
      busy: movingOnPurpose({ dragging: b.dragging, surface: w.surface.kind, pinned: w.pin !== null, action: b.actionName }),
    });
    if (plan.rehome) rehomes++;
  }, 16);
  const ok = await walkAcross(b, w.monitors[0], w.monitors[1], 1);
  clearInterval(check);
  const rects = calls.filter((c) => c.t >= t0 && c.cmd === "set_window_rect").map((c) => c.args);
  const isScreen = (r: any) => [A, B].some((m) => r.x === m.bounds.x && r.y === m.bounds.y && r.w === m.bounds.w && r.h === m.bounds.h - 1);
  const straddled = rects.filter((r) => !isScreen(r)).length + calls.filter((c) => c.t >= t0 && c.cmd === "plugin:window|set_position").length;
  const s = B.scale * w.size, boxL = w.fx - 140 * s, boxR = w.fx + 140 * s;
  const onB = boxL >= B.bounds.x && boxR <= B.bounds.x + B.bounds.w;
  w.stageMode = false;
  setMonitors([{ bounds: { x: 0, y: 0, w: 1920, h: 1080 }, work: { x: 0, y: 0, w: 1920, h: 1040 }, scale: 1, primary: true }]);
  await w.refreshMonitors();
  return {
    name: "cross-screens",
    pass: ok && straddled === 0 && onB && Math.abs(w.fy - 900) < 1 && rehomes === 0,
    arrived: ok, wouldBeSentBack: rehomes, windowRects: rects.length, straddlingMoves: straddled, endsFullyOnScreen2: onB, floor: Math.round(w.fy),
  };
}

async function run() {
  const stage = document.getElementById("stage")!;
  const b = new Buddy(stage);
  registerCore(b); registerLife(b); registerWork(b); registerPlay(b);
  await b.world.init();
  b.onFrame = () => {
    b.world.applyPosition();
    const w = b.world, dpr = window.devicePixelRatio || 1;
    shown.push(w.winRect.x + stageX * dpr);
    limbs.push({ act: b.actionName, v: LIMBS.map((k) => b.pose[k]), t: performance.now(), sy: b.pose.sy });
    if (b.actionName === "walk" || b.actionName === "run") {
      const P = b.pose, f = b.facing || 1, bx = w.fx / w.scale + f * P.x;
      const [lx, ly] = legFK(P.lL1, P.lL2), [rx, ry] = legFK(P.lR1, P.lR2);
      feet.push({ x: [bx + f * (-9 + lx), bx + f * (9 + rx)], y: [P.hipY + ly, P.hipY + ry] });
    }
  };
  b.world.onStageOffset = (x) => { stageX = x; };
  b.start();
  // warm-up (unmeasured): first-run code loading and GC otherwise land in the first scenario
  void b.play("wave", undefined, { force: true });
  await sleep(1200);
  void b.play("idle", undefined, { force: true });
  await sleep(1200);

  const res = [];
  res.push(await scenario(b, "idle", 6000, () => void b.play("idle", undefined, { force: true })));
  res.push(await scenario(b, "sleep", 6000, () => void b.play("sleep", undefined, { force: true })));
  await b.play("wakeUp", undefined, { force: true });
  res.push(await scenario(b, "walk", 6000, () => void b.play("walk", { x: 0 }, { force: true })));
  // the same walk with smooth movement: the window covers the monitor, he moves inside it
  b.world.stageMode = true;
  b.world.fx = 1700;
  b.world.applyPosition(true);
  await sleep(300);
  res.push(await scenario(b, "walk-smooth", 6000, () => void b.play("walk", { x: 0 }, { force: true })));
  b.world.stageMode = false;
  res.push(await crossing(b));
  res.push(await scenario(b, "jump", 2500, () => void b.play("jumpTo", { x: b.world.fx - 300, y: b.world.fy }, { force: true })));
  res.push(await scenario(b, "actions", 6000, () => {
    const seq = ["wave", "celebrate", "hop", "poke", "think", "wave"];
    seq.forEach((a, i) => setTimeout(() => void b.play(a, undefined, { force: true }), i * 900));
  }));
  return res;
}

(window as any).benchResult = run().catch((e) => ({ error: String(e?.stack ?? e) }));
