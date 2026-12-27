// Reusable body-language building blocks for actions.
import type { Buddy } from "../buddy";
import type { Pose } from "../pose";
import { arc, env, leave, seg, snapIn } from "../pose";
import { SIT_Y } from "../rig";
import { LEG, legIK, footAt, hipBob } from "../legs";

/** Walk/run cycle. phase in radians; amp 1 = walk, ~1.5 = run. */
export function gait(p: Pose, phase: number, amp = 1) {
  const s = Math.sin(phase), c = Math.cos(phase);
  p.lL1 = s * 26 * amp;
  p.lR1 = -s * 26 * amp;
  p.lL2 = Math.max(0, -c) * 34 * amp;
  p.lR2 = Math.max(0, c) * 34 * amp;
  // arms swing against the legs; the forearm drags a beat behind the shoulder (overlap), so the
  // hand traces an arc instead of the whole arm swinging stiff like a pendulum
  const sl = Math.sin(phase - 0.7);
  p.aL1 = 12 + s * 15 * amp;
  p.aR1 = 10 - s * 15 * amp;
  p.aL2 = 10 + Math.max(0, sl) * 24 * amp;
  p.aR2 = 12 + Math.max(0, -sl) * 24 * amp;
  p.hipY = -Math.abs(c) * 3 * amp;
  p.y += -Math.abs(c) * 2.5 * (amp - 0.7);
  p.torso = 3 * amp;
  p.head = -Math.sin(phase * 2) * 1.5;
}

/** Walk/run with planted feet (see legs.ts). `stride` = how far the body travels per π of phase,
 *  in rig px: callers advance phase by distance (18 walking, 26 running), so feet don't slide.
 *  Arms, torso and head swing as in gait(); legs and hip bob come from where the feet must be. */
export function gaitPlanted(p: Pose, phase: number, stride: number, run = false, weight = 1) {
  const y0 = p.y;
  gait(p, phase, run ? 1.6 : 1);
  p.y = y0; // no whole-body hop: it lifted the planted foot off the floor
  // Weight (Williams: "it's the up and down of the masses"): just after each contact the knee gives
  // and the body sinks (the "down" position), then rises over the passing position. The feet stay
  // planted because the legs are solved for the lowered hips below.
  const down = stepDown(phase) * weight;
  p.hipY = hipBob(phase, stride) + down * (run ? 3.2 : 2.2);
  p.head += stepDown(phase - 0.35) * 2 * weight; // the head nods with it, a beat late
  p.headY += stepDown(phase - 0.35) * 1.2 * weight;
  const lift = run ? 9 : 6;
  const [lx, ly] = footAt(phase, stride, 0, lift), [rx, ry] = footAt(phase, stride, 1, lift);
  [p.lL1, p.lL2] = legIK(lx, 2 * LEG - p.hipY + ly);
  [p.lR1, p.lR2] = legIK(rx, 2 * LEG - p.hipY + ry);
}

/** 0..1 per step, peaking just after each foot contact (contacts are at phase π/2 + kπ). */
export const stepDown = (phase: number) => Math.pow(Math.max(0, Math.sin(2 * phase - Math.PI / 2 - 0.6)), 1.5);

/** How far his hips drop to sit: onto the edge he stands on, or, with no room below it, not quite to the floor. */
export const seatDrop = (p: Pose) => FLOOR_SEAT + (SIT_Y - FLOOR_SEAT) * p.ledge;
const FLOOR_SEAT = 20;

/** Sitting. On an edge (taskbar, window top): hips on the ground line, legs dangling & swinging. With no
 *  room under the edge (p.ledge 0: an auto-hide taskbar, so his floor is the bottom of the screen) the
 *  legs would be off the screen, so he sits on the floor cross-legged instead, a knee bobbing now and then. */
export function sit(p: Pose, t: number, swing = 1) {
  const e = p.ledge, mix = (floor: number, edge: number) => floor + (edge - floor) * e;
  p.y += seatDrop(p);
  const bobL = Math.max(0, Math.sin(t * 2.2)) * 7 * swing, bobR = Math.max(0, Math.sin(t * 2.2 + 2.2)) * 7 * swing;
  p.lL1 = mix(-74 - bobL, 14 + Math.sin(t * 2.2) * 14 * swing);
  p.lR1 = mix(74 + bobR, 14 + Math.sin(t * 2.2 + 2.2) * 14 * swing);
  p.lL2 = mix(-132 - bobL, 4 + Math.max(0, Math.sin(t * 2.2 + 1)) * 12 * swing);
  p.lR2 = mix(132 + bobR, 4 + Math.max(0, Math.sin(t * 2.2 + 3.2)) * 12 * swing);
  p.shadow = 1 - e;
}

/** Part-way into (or out of) a sit. `s` 0 standing … 1 hips on the seat; `out` 0 feet still planted under
 *  him, knees bent … 1 the seated legs. */
export function sitAt(p: Pose, t: number, swing: number, s: number, out: number) {
  const y0 = p.y;
  sit(p, t, swing);
  const drop = seatDrop(p) * s, d = Math.min(drop, 2 * LEG - 5);
  p.y = y0 + drop;
  const [q1, q2] = legIK(4, 2 * LEG - d);
  p.lL1 = -q1 + (p.lL1 + q1) * out; p.lL2 = -q2 + (p.lL2 + q2) * out;
  p.lR1 = q1 + (p.lR1 - q1) * out; p.lR2 = q2 + (p.lR2 - q2) * out;
  p.shadow = 1 - s * p.ledge;
}

/** Knees give by `d` rig px (≤ 22): the hips sink, the feet stay on the floor, the knees go out to the sides. */
export function crouch(p: Pose, d: number) {
  d = Math.max(0, Math.min(22, d));
  const [a, b] = legIK(2, 2 * LEG - d);
  p.hipY += d;
  p.lR1 = a; p.lR2 = b; p.lL1 = -a; p.lL2 = -b;
}

/** Legs tucked up in the air, each to its own side (never crossed), one a touch higher. k 0..1. */
export function tuck(p: Pose, k: number) {
  p.lL1 = -40 * k; p.lL2 = -74 * k; p.lR1 = 32 * k; p.lR2 = 62 * k;
}

/** A hop as one event: crouch, off the floor on a gravity arc, a landing whose squash holds long enough to
 *  be seen at 10 fps and then recoils once. Sets y, squash and legs; returns the height (0..1). */
export function hop(p: Pose, t: number, at: number, air: number, h: number) {
  const pre = env(t, at - 0.14, at - 0.05, at, at + 0.04);
  const u = (t - at) / air, up = u > 0 && u < 1 ? arc(u) : 0;
  const land = env(t, at + air - 0.001, at + air, at + air + 0.1, at + air + 0.24);
  const back = env(t, at + air + 0.16, at + air + 0.24, at + air + 0.26, at + air + 0.4);
  if (pre > 0 || land > 0) crouch(p, Math.max(8 * pre, (4 + h * 0.18) * land));
  if (up > 0) tuck(p, up * Math.min(1, h / 34));
  p.y -= up * h;
  p.sy *= 1 - 0.05 * pre + (up > 0 ? 0.07 * Math.abs(1 - 2 * u) : 0) - 0.07 * land + 0.025 * back;
  p.sx = 1 / Math.sqrt(p.sy);
  return up;
}

/** A hand to his brow (shading his eyes), temple or hair: the arm folds back in front of him.
 *  `phi` = the forearm's angle from straight up, − towards his face: −35 brow, −20 temple, −62 lens. */
export function toBrow(p: Pose, side: "L" | "R" = "R", k = 1, phi = -35) {
  const a1 = 8 + 110 * k, a2 = 6 + (phi + 12 - 6) * k;
  if (side === "R") { p.aR1 = a1; p.aR2 = a2; } else { p.aL1 = a1; p.aL2 = a2; }
}

/** Both hands holding something to his eyes (HATS.binoculars, HATS.camera); the second hand a beat behind. */
export function eyesUp(p: Pose, k: number, k2 = k) { toBrow(p, "R", k, -56); toBrow(p, "L", k2, -52); }

/** Holding something up beside his hair where all of it can be seen (at his cheek it covered his face). */
export function holdBeside(p: Pose, side: "L" | "R" = "R", k = 1) {
  if (side === "R") { p.aR1 = 8 + 106 * k; p.aR2 = 6 + 36 * k; } else { p.aL1 = 8 + 106 * k; p.aL2 = 6 + 36 * k; }
}

/** Thumbs up, out beside his chin. */
export function thumbsUp(p: Pose, k = 1) {
  p.aR1 = 8 + 74 * k; p.aR2 = 6 + 30 * k;
  if (k > 0.5) p.propR = "thumb";
}

/** A sweat drop off one temple, flying clear of his hair. */
export function sweatDrop(b: Buddy) {
  const h = b.headPos(), s = Math.random() < 0.5 ? -1 : 1;
  b.fx.emit("sweat", h.x + s * 74, h.y - 26 + Math.random() * 20, { vx: s * 34, vy: -34, g: 240, life: 0.9, s: 1.3 });
}

/** Hand near the mouth (right arm by default). */
export function handToMouth(p: Pose, side: "L" | "R" = "R", k = 1) {
  if (side === "R") { p.aR1 = 8 + (-142 - 8) * k; p.aR2 = 6 + (36 - 6) * k; }
  else { p.aL1 = 8 + (-142 - 8) * k; p.aL2 = 6 + (36 - 6) * k; }
}

/** Both hands held in front of the chest (book, phone…) */
export function holdFront(p: Pose, k = 1) {
  // low enough that a book or a box stays under his chin
  p.aL1 = 8 + (-30 - 8) * k; p.aL2 = 6 + (-62 - 6) * k;
  p.aR1 = 8 + (-26 - 8) * k; p.aR2 = 6 + (-62 - 6) * k;
}

/** Holding a sign on a stick up beside his head (right hand), from key poses: a dip (anticipation),
 *  a snap up with a stretch that recoils, then a moving hold where the free hand presents the sign
 *  ("look!") and every few seconds a quick pump that sets the board wobbling (the rig lags it behind
 *  the fist). Lowers it again in the last 0.4 s when `dur` is finite. Returns how raised it is (0..1). */
export function picket(p: Pose, t: number, dur = Infinity) {
  const dip = env(t, 0, 0.12, 0.14, 0.3);                 // anticipation: down and in
  const up = snapIn(seg(t, 0.14, 0.36));                  // the raise
  const down = Number.isFinite(dur) ? leave(seg(t, dur - 0.4, dur)) : 0;
  const k = up * (1 - down);
  // the sign comes into view once the fist is up by his hair, as if pulled from behind his head
  // (in front of his chest it's the old placard-round-the-neck look, even for a frame)
  p.propR = k > 0.82 && down < 0.04 ? "picket" : "";
  // a pump every 2.6 s once the sign is up: a quick lift and drop (the board keeps wobbling after)
  const tp = t - 1.4, pump = tp > 0 ? env(tp % 2.6, 0, 0.09, 0.15, 0.34) : 0;
  p.aR1 = 8 - 22 * dip + (106 - 8) * k + 9 * pump * k;
  p.aR2 = 6 + (14 - 6) * k - 6 * pump * k;
  // the free hand, 0.08 s behind: out to the side, palm up, presenting it (no twinned arms)
  const kL = snapIn(seg(t, 0.22, 0.46)) * (1 - down);
  p.aL1 = 8 + (52 - 8) * kL; p.aL2 = 6 + (-58 - 6) * kL;
  // body: crouch on the dip, stretch tall on the raise, recoil, settle; a lean away from the sign
  const stretch = env(t, 0.14, 0.3, 0.3, 0.55);
  p.sy = 1 - 0.05 * dip + 0.05 * stretch * (1 - down) + 0.012 * pump * k;
  p.y = 3 * dip - 5 * stretch * (1 - down);
  p.rot = -3 * k;
  p.head = -4 * k;
  return k;
}

/** Arms raised: the rig stretches them and tucks them behind the head, so the hands
 *  pop out beside the ears ("banzai"). spread opens them a little wider. */
export function armsUp(p: Pose, k = 1, spread = 0) {
  const a1 = 118 + spread * 0.15, a2 = 34;
  // not twins: the left a touch lower with its elbow more bent, so the pose doesn't read as a mirror image
  p.aL1 = 8 + (a1 - 8 - 7) * k; p.aL2 = 6 + (a2 + 9 - 6) * k;
  p.aR1 = 8 + (a1 - 8) * k; p.aR2 = 6 + (a2 - 6) * k;
}

/** One arm raised to the side for a wave; returns nothing, oscillates the forearm. */
export function wave(p: Pose, t: number, side: "L" | "R" = "R") {
  const w = Math.sin(t * 14) * 24;
  if (side === "R") { p.aR1 = 116; p.aR2 = 44 + w; }
  else { p.aL1 = 116; p.aL2 = 44 + w; }
}

/** Typing on a laptop on the lap. */
export function typing(p: Pose, t: number, speed = 1) {
  p.aL1 = -14; p.aR1 = -14;
  p.aL2 = -38 + Math.max(0, Math.sin(t * 22 * speed)) * 10;
  p.aR2 = -38 + Math.max(0, Math.sin(t * 22 * speed + 2.1)) * 10;
  p.lookY = 0.55; p.pupilY = 0.9;
  p.head = 4;
}

/** Arms crossed over the chest */
export function armsCrossed(p: Pose) {
  p.aL1 = -60; p.aL2 = -78; p.aR1 = -50; p.aR2 = -84;
}

export const wobble = (t: number, f = 1, a = 1) => Math.sin(t * f * 6.283) * a;
