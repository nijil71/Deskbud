// Dev-only: holds the buddy in a dance pose chosen from outside (scripts/dance-preview.mjs sets
// window.pv = { style, beats, energy } and screenshots), so the moves can be checked frame by frame
// without the music, the host or a window on the desktop.
import "./tauri-stub";

const { Buddy } = await import("../buddy/buddy");
const { registerCore } = await import("../buddy/anims/core");
const { dancePose } = await import("../buddy/dance");
const { CX, GROUND } = await import("../buddy/rig");
await import("../style.css");

const w = window as any;
const stage = document.getElementById("stage")!;
stage.style.left = `${160 - CX}px`;
stage.style.top = `${300 - 30 - GROUND}px`;

const b = new Buddy(stage);
registerCore(b);
w.pv = { style: "groove", beats: 0, energy: 0.8, sinceDrop: Infinity };
b.register("preview", () => ({
  name: "preview", dur: Infinity, fps: "high", priority: 9, noLook: true, noBlink: true,
  update(_b: unknown, _t: number, _dt: number, p: any) {
    if (w.pv.raw) { Object.assign(p, w.pv.raw); return; } // calibration: set channels directly
    dancePose(p, w.pv.style, w.pv.beats, { energy: w.pv.energy, sinceDrop: w.pv.sinceDrop });
  },
}));
await b.world.init();
b.start();

if (new URLSearchParams(location.search).has("live")) {
  // End to end: simulated beat estimates (as the host sends them: 10 a second, a little off each
  // time) drive the real rhythm service, beat clock, style choice and dance action on the buddy's
  // own frame loop. Records where his feet are, so the script can check they land on the beat.
  const { registerDance } = await import("../buddy/anims/dance");
  const { registerLife } = await import("../buddy/anims/life");
  const { rhythm } = await import("../services/rhythm");
  registerLife(b);
  registerDance(b);
  b.musicOn = true;
  const BPM = 124, P = 60_000 / BPM, T0 = performance.now() + 137; // true beats: T0 + k·P
  let seed = 3;
  const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2 ** 31) / 2 ** 31) * 2 - 1;
  w.truth = { T0, P };
  const samples: { t: number; y: number; name: string }[] = [];
  w.samples = samples;
  setInterval(() => {
    const now = performance.now();
    const since = (((now - T0) % P) + P) % P;
    rhythm.onGroove({ active: true, bpm: BPM, conf: 0.6, next_ms: P - since + rnd() * 20, period_ms: P * (1 + rnd() * 0.003), loud: 0.9, bass: 0.6, bright: 0.6, busy: 4, drop: false, silent: false }, now);
    if (rhythm.grooving(now) && b.actionName !== "dance") void b.play("dance", undefined, { force: true });
  }, 100);
  const rec = () => { samples.push({ t: performance.now(), y: b.pose.y, name: b.actionName }); requestAnimationFrame(rec); };
  requestAnimationFrame(rec);
} else void b.play("preview", undefined, { force: true });
w.demoReady = true;
export {};
