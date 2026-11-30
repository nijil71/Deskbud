// Planted feet for walking and running.
//
// The walk cycle used to swing the legs with sine waves. Per half-step the body moves 18 px, but a
// planted foot swept ~26 px back under the hip: every step slid ~8 px along the taskbar. Here the
// planted foot moves back exactly as far as the body moves forward (so it stays put), the other
// foot swings forward in a lifted arc, and the leg angles are solved from where each foot must be
// (two-bone IK). Pure math, no DOM, so it's unit-tested.

/** Thigh and shin length (rig.ts draws each leg segment 15 px). */
export const LEG = 15;
/** Hip joint height in body coords (rig.ts: legs start 2 px above the body origin). */
export const HIP_Y0 = -2;
const REACH = 2 * LEG - 0.01;

/** Two-bone IK: foot target relative to the hip (+x forward, +y down) → [thigh, knee] angles in the
 *  rig's convention (degrees; thigh + = forward, knee + = bent with the knee in front). */
export function legIK(dx: number, dy: number): [number, number] {
  let d = Math.hypot(dx, dy);
  if (d > REACH) { dx *= REACH / d; dy *= REACH / d; d = REACH; }
  d = Math.max(d, 4);
  const phi = Math.atan2(dx, dy);                              // from straight down, forward +
  const alpha = Math.acos(Math.min(1, d / (2 * LEG)));         // hip angle between thigh and target
  return [((phi + alpha) * 180) / Math.PI, (2 * alpha * 180) / Math.PI];
}

/** Forward kinematics, exactly as rig.ts draws a leg: foot position relative to the hip. */
export function legFK(a1: number, a2: number): [number, number] {
  const t1 = (-a1 * Math.PI) / 180, t2 = t1 + (a2 * Math.PI) / 180;
  const kx = -Math.sin(t1) * LEG, ky = Math.cos(t1) * LEG;
  return [kx - Math.sin(t2) * LEG, ky + Math.cos(t2) * LEG];
}

/** How far the hip must dip at foot contact so both feet, a stride apart, still reach the floor. */
export function contactDip(stride: number) {
  const a = stride / 2;
  return 2 * LEG - Math.sqrt(Math.max(0, REACH * REACH - a * a));
}

/** Where a foot is during the cycle, relative to its hip (+x forward, y = 0 on the floor, − = up).
 *  `stride` = how far the body travels per half cycle (π of phase); `side` 0 = left, 1 = right.
 *  Stance (half the cycle): the foot slides back exactly `stride` → planted. Swing: eases forward
 *  by `stride` with a lift. Phase is the same as the old sine gait (left foot forward at π/2). */
export function footAt(phase: number, stride: number, side: 0 | 1, lift: number): [number, number] {
  const a = stride / 2;
  const u = (((phase + side * Math.PI - Math.PI / 2) % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI);
  if (u < Math.PI) return [a - (2 * a * u) / Math.PI, 0];                 // stance: planted
  const k = (u - Math.PI) / Math.PI;                                     // swing 0 → 1
  return [-a + 2 * a * (0.5 - 0.5 * Math.cos(k * Math.PI)), -lift * Math.sin(k * Math.PI)];
}

/** Hip height for this phase: lowest at foot contact (feet spread), back up mid-step. */
export function hipBob(phase: number, stride: number) {
  return (1 - Math.abs(Math.cos(phase))) * contactDip(stride);
}
