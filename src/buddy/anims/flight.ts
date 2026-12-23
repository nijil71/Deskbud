// Getting about in the air, for the jetpack (crazy.ts) and for pointing at things (point.ts).
import type { Buddy } from "../buddy";
import { rand, type Pose } from "../pose";
import { CX, GROUND } from "../rig";

/** Point (lx, ly) in his own frame (rig px from his feet, y up is negative) → box coordinates,
 *  through the root transform the rig uses (feet translate, rotate, squash, mirror). */
export function boxPt(b: Buddy, p: Pose, lx: number, ly: number): [number, number] {
  const f = b.facing < 0 ? -1 : 1;
  const x = lx * p.sx * f, y = ly * p.sy;
  const r = (p.rot * Math.PI) / 180, c = Math.cos(r), s = Math.sin(r);
  return [CX + p.x + x * c - y * s, GROUND + p.y + x * s + y * c];
}

/** Move him to (fx, fy) on screen, dragging live particles back so trails stay put. */
export function moveTo(b: Buddy, fx: number, fy: number) {
  const w = b.world, s = w.scale;
  b.fx.shift((fx - w.fx) / s, (fy - w.fy) / s);
  w.fx = fx; w.fy = fy;
}

/** He's off the ground when it ends early (dragged off, or something more important):
 *  let gravity have him rather than leave him hanging in the air. */
export function fallIfAloft(b: Buddy) {
  const w = b.world;
  if (b.dragging || w.fy >= w.floorY() - 2) { w.surface = { kind: "floor" }; return; }
  w.launch(0, 0);
  setTimeout(() => { if (!b.dragging && !["airborne", "dragged", "point"].includes(b.actionName)) void b.play("airborne", undefined, { force: true }); }, 0);
}

/** The jetpack's two nozzles, burning. */
export function flames(b: Buddy, p: Pose, dt: number, rate: number, power: number, smoke = 0.3) {
  for (const sx of [-1, 1]) {
    if (Math.random() > dt * rate) continue;
    const [x, y] = boxPt(b, p, sx * 30, -28), r = (p.rot * Math.PI) / 180;
    b.fx.emit("flame", x, y, { vx: -Math.sin(r) * 160 * power + rand(-15, 15), vy: Math.cos(r) * 160 * power, life: 0.3, s: 0.9 * power, s1: 0.2 });
    if (Math.random() < smoke) b.fx.emit("smoke", x, y + 6, { vx: rand(-20, 20), vy: 30, life: 1.1, s: 0.5, s1: 1.6 });
  }
}
