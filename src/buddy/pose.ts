// The pose is a flat bag of animation channels. Actions write targets into it
// each frame; always-on layers (breathing, blinking, look) add on top.

export type EyeMode = "normal" | "happy" | "closed" | "dizzy" | "wide" | "sad" | "squint" | "heart";
export type Mouth = "o" | "smile" | "grin" | "open" | "flat" | "yawn" | "frown" | "wavy" | "tongue" | "shh" | "sip";

export interface Pose {
  x: number; y: number;          // root offset (px)
  rot: number;                   // lean around feet (deg)
  sx: number; sy: number;        // squash & stretch around feet
  face: number;                  // facing: 1 right, -1 left (animated through 0 = turn)
  torso: number;                 // torso tilt (deg)
  hipY: number;                  // body bob
  head: number;                  // head tilt (deg)
  headX: number; headY: number;
  lookX: number; lookY: number;  // -1..1, features parallax (3/4 head turn)
  pupilX: number; pupilY: number;// -1..1 pupil inside eye
  eyes: number;                  // openness 0..1
  lidTilt: number;               // eyelid slant: + sad (outer corners droop), − determined/cross
  eyeMode: EyeMode;
  mouth: Mouth;
  blush: number;
  glassesY: number;              // glasses slipping down the nose
  aL1: number; aL2: number;      // left arm shoulder / elbow (out = +)
  aR1: number; aR2: number;      // right arm
  lL1: number; lL2: number;      // left leg hip (forward = +) / knee
  lR1: number; lR2: number;
  propL: string; propR: string;  // prop ids held in hands
  hat: string;                   // accessory on head ("" = skin default)
  shadow: number;                // ground shadow opacity multiplier
}

export const NUMERIC_KEYS = [
  "x", "y", "rot", "sx", "sy", "face", "torso", "hipY", "head", "headX", "headY", "lookX", "lookY",
  "pupilX", "pupilY", "eyes", "lidTilt", "blush", "glassesY", "aL1", "aL2", "aR1", "aR2", "lL1", "lL2", "lR1", "lR2", "shadow",
] as const;
type NumKey = (typeof NUMERIC_KEYS)[number];

export function basePose(): Pose {
  return {
    x: 0, y: 0, rot: 0, sx: 1, sy: 1, face: 1, torso: 0, hipY: 0,
    head: 0, headX: 0, headY: 0, lookX: 0, lookY: 0, pupilX: 0, pupilY: 0,
    eyes: 1, lidTilt: 0, eyeMode: "normal", mouth: "o", blush: 0, glassesY: 0,
    aL1: 8, aL2: 6, aR1: 8, aR2: 6, lL1: 0, lL2: 0, lR1: 0, lR2: 0,
    propL: "", propR: "", hat: "", shadow: 1,
  };
}

export function copyPose(dst: Pose, src: Pose) {
  for (const k of NUMERIC_KEYS) (dst as any)[k] = src[k];
  dst.eyeMode = src.eyeMode; dst.mouth = src.mouth;
  dst.propL = src.propL; dst.propR = src.propR; dst.hat = src.hat;
}

/** Channels carried through transitions by inertialization. Facing is animated on its own, and
 *  eye openness / blush would look wrong pushed past their limits by momentum. */
export const INERT_KEYS = NUMERIC_KEYS.filter((k) => k !== "face" && k !== "eyes" && k !== "blush");

/** Momentum-preserving transitions ("inertialization", Bollo GDC 2018; Holden's write-ups).
 *  When an action takes over, the new action's pose is shown plus an offset: how far the visible
 *  pose was from it, moving at the speed the visible pose was moving. The offset then decays to 0
 *  through a critically damped spring. Unlike cross-fading to a frozen snapshot, an arm mid-swing
 *  keeps swinging into the new action instead of stopping dead. */
export class Inertializer {
  private off = new Float64Array(INERT_KEYS.length);
  private offV = new Float64Array(INERT_KEYS.length);
  private prev = new Float64Array(INERT_KEYS.length);
  private vel = new Float64Array(INERT_KEYS.length);
  private tracked = false;
  private y = 0; // spring decay rate (from the half-life)
  active = false;

  /** A new action took over: `shown` is what was on screen last frame, `next` the new action's pose. */
  start(shown: Pose, next: Pose, halflife: number) {
    this.y = (2 * Math.LN2) / Math.max(0.01, halflife); // critically damped: damping/2 = 2·ln2 / half-life
    INERT_KEYS.forEach((k, i) => {
      this.off[i] = shown[k] - next[k];
      this.offV[i] = this.tracked ? this.vel[i] : 0;
    });
    this.active = true;
  }

  /** Add the decaying offset to `out` (the new action's pose this frame). */
  apply(out: Pose, dt: number) {
    if (!this.active) return;
    const y = this.y, e = Math.exp(-y * dt);
    let left = 0;
    INERT_KEYS.forEach((k, i) => {
      const x = this.off[i], v = this.offV[i], j1 = v + x * y;
      this.off[i] = e * (x + j1 * dt);
      this.offV[i] = e * (v - j1 * y * dt);
      (out as any)[k] += this.off[i];
      left = Math.max(left, Math.abs(this.off[i]));
    });
    if (left < 1e-3) this.active = false;
  }

  /** Call once per frame with the pose that was shown, to know how fast it's moving. */
  track(shown: Pose, dt: number) {
    INERT_KEYS.forEach((k, i) => {
      if (this.tracked && dt > 0) this.vel[i] = (shown[k] - this.prev[i]) / dt;
      this.prev[i] = shown[k];
    });
    this.tracked = true;
  }
}

/** Blend numeric channels; discrete channels switch at the halfway point. */
export function blendPose(out: Pose, a: Pose, b: Pose, t: number) {
  for (const k of NUMERIC_KEYS) (out as any)[k] = a[k as NumKey] + (b[k as NumKey] - a[k as NumKey]) * t;
  const d = t < 0.5 ? a : b;
  out.eyeMode = d.eyeMode; out.mouth = d.mouth; out.hat = d.hat;
  out.propL = b.propL || (t < 0.5 ? a.propL : ""); out.propR = b.propR || (t < 0.5 ? a.propR : "");
}

// ------------------------------------------------------------------ easing & motion math

export const clamp = (v: number, a: number, b: number) => (v < a ? a : v > b ? b : v);
export const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
export const easeInOut = (t: number) => (t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2);
export const easeOut = (t: number) => 1 - Math.pow(1 - t, 3);
export const easeIn = (t: number) => t * t * t;
export const easeOutBack = (t: number) => {
  const c1 = 1.70158, c3 = c1 + 1;
  return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
};
/** 0→1→0 bump over [0,1] */
export const bump = (t: number) => Math.sin(clamp(t, 0, 1) * Math.PI);
/** Phase-windowed progress: maps t in [a,b] to 0..1 */
export const seg = (t: number, a: number, b: number) => clamp((t - a) / (b - a), 0, 1);
export const rand = (a: number, b: number) => a + Math.random() * (b - a);
export const pick = <T,>(arr: T[]): T => arr[(Math.random() * arr.length) | 0];

/** Damped spring for secondary motion: x'' = k·(target − x) − d·x'.
 *  Stepped with the exact closed-form solution (target held over the step), so one call costs the
 *  same at any dt and the motion is identical at 60, 20 or 10 fps: six 1/60 s steps land exactly
 *  where one 0.1 s step does. (It used to sub-step at 240 Hz, which was stable but only approximate,
 *  and did up to 24 iterations per spring per frame at the 10 fps idle rate.) */
export class Spring {
  v = 0;
  x: number; k: number; d: number;
  constructor(x = 0, k = 120, d = 12) { this.x = x; this.k = k; this.d = d; }
  step(target: number, dt: number) {
    if (!Number.isFinite(target)) target = 0;
    if (dt <= 0) return this.x;
    const k = this.k, y0 = this.x - target, v0 = this.v;
    if (!(k > 1e-9)) {
      // no stiffness: velocity just decays with damping
      const e = Math.exp(-this.d * dt);
      this.x += this.d > 1e-9 ? (v0 * (1 - e)) / this.d : v0 * dt;
      this.v = v0 * e;
    } else {
      const w0 = Math.sqrt(k), zeta = this.d / (2 * w0), a = zeta * w0;
      let y: number, v: number;
      if (Math.abs(zeta - 1) < 1e-4) {
        // critically damped
        const e = Math.exp(-a * dt), c = v0 + a * y0;
        y = e * (y0 + c * dt);
        v = e * (v0 - a * c * dt);
      } else if (zeta < 1) {
        // underdamped: overshoots and settles
        const wd = w0 * Math.sqrt(1 - zeta * zeta), e = Math.exp(-a * dt), cs = Math.cos(wd * dt), sn = Math.sin(wd * dt);
        y = e * (y0 * cs + ((v0 + a * y0) / wd) * sn);
        v = e * (v0 * cs - ((a * v0 + k * y0) / wd) * sn);
      } else {
        // overdamped: creeps in without overshoot
        const s = w0 * Math.sqrt(zeta * zeta - 1), r1 = -a + s, r2 = -a - s;
        const c1 = (v0 - r2 * y0) / (r1 - r2), c2 = y0 - c1, e1 = Math.exp(r1 * dt), e2 = Math.exp(r2 * dt);
        y = c1 * e1 + c2 * e2;
        v = c1 * r1 * e1 + c2 * r2 * e2;
      }
      this.x = target + y;
      this.v = v;
    }
    if (!Number.isFinite(this.x) || !Number.isFinite(this.v)) { this.x = target; this.v = 0; } // never poison the drawing
    return this.x;
  }
  kick(v: number) { this.v += v; }
  get settled() { return Math.abs(this.v) < 0.02; }
}
