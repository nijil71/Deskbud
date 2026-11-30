// Dev-only animation benchmark: runs the real buddy (rig, actions, frame scheduler) in a headless
// browser and measures frame pacing, per-frame cost and window moves. Driven by scripts/bench.mjs.
import { calls } from "./tauri-stub";
import "../style.css";
import { Buddy } from "../buddy/buddy";
import { registerCore } from "../buddy/anims/core";
import { registerLife } from "../buddy/anims/life";
import { registerWork } from "../buddy/anims/work";
import { registerPlay } from "../buddy/anims/play";

const shown: number[] = [];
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

async function run() {
  const stage = document.getElementById("stage")!;
  const b = new Buddy(stage);
  registerCore(b); registerLife(b); registerWork(b); registerPlay(b);
  await b.world.init();
  b.onFrame = () => {
    b.world.applyPosition();
    const w = b.world, dpr = window.devicePixelRatio || 1;
    shown.push(w.winRect.x + stageX * dpr);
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
  res.push(await scenario(b, "actions", 6000, () => {
    const seq = ["wave", "celebrate", "hop", "poke", "think", "wave"];
    seq.forEach((a, i) => setTimeout(() => void b.play(a, undefined, { force: true }), i * 900));
  }));
  return res;
}

(window as any).benchResult = run().catch((e) => ({ error: String(e?.stack ?? e) }));
