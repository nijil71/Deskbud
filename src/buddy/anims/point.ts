// "Where's the save button?": he flies over, foam finger first, and points at it until you've got it.
// The ring round it (ui/ring.ts) is there at once; he arrives a second later.
//
// Four parts: a short crouch, the flight (the finger comes out on the way), the point itself (a jab,
// then a held pose with a jab every couple of seconds, and a look back at you), and down to the floor.
import type { Action, Buddy } from "../buddy";
import { clamp, easeInOut, easeOut, env, seg, snapIn, type Pose } from "../pose";
import { CX, GROUND } from "../rig";
import { standFor, type Stand } from "../pointspot";
import type { Rect } from "../screens";
import type { Monitor } from "../world";
import { fallIfAloft, flames, moveTo } from "./flight";

export interface PointArgs {
  /** the thing, in screen px */
  at: Rect;
  /** you've got it (or it moved away): time to go */
  over?: () => boolean;
  calm?: boolean;
}

const UP = 0.3;        // the crouch
const STAY = 8;        // how long he points when you don't go there
const DOWN = 1.0;      // back to the floor

/** The pointing arm, k 0..1. Level: straight out to the side. Up: beside his hair, finger to the sky. */
export function pointPose(p: Pose, how: Stand["how"], k: number, jab = 0, down = 0) {
  if (how === "level") { p.aR1 = 8 + (84 - down - 8) * k; p.aR2 = 6 + (2 - 6) * k; p.torso += 3 * k; p.x += 7 * jab; }
  else { p.aR1 = 8 + (118 - 8) * k; p.aR2 = 6 + (30 - 6) * k; p.torso -= 2 * k; p.y -= 7 * jab; }
  // the other arm goes back and down, for balance
  p.aL1 = 8 + (30 - 8) * k; p.aL2 = 6 + (24 - 6) * k;
  p.propR = k > 0.05 ? "finger" : "";
}

export function registerPoint(b: Buddy) {
  b.register("point", (a: PointArgs): Action => {
    let x0 = 0, y0 = 0, to: Stand, mon: Monitor, far = false, aloft = false, fly = 0.9, arrived = -1, left = -1, homeX = 0, lx = 0, ly = 0, landed = -1, sp = 1;
    const w = b.world;
    /** flame strength follows how hard he's climbing */
    const burn = (b: Buddy, p: Pose, dt: number, power: number, smoke = 0.3) => { if (w.surface.kind === "air") flames(b, p, dt, 34, power, smoke); };
    return {
      name: "point", dur: Infinity, fps: "high", priority: 5, blend: 0.12, noLook: true, scene: "jetpack",
      enter(b) {
        const cx = a.at.x + a.at.w / 2, cy = a.at.y + a.at.h / 2, here = w.monitorAt(w.fx);
        mon = w.monitorAt(cx, cy);
        far = mon.bounds.x !== here.bounds.x || mon.bounds.y !== here.bounds.y;
        // his window covers that whole screen, and he's drawn at its scaling
        w.pin = mon;
        if (far) {
          // another screen: he comes up from under its edge
          w.fx = clamp(cx - 260 * w.scale, mon.work.x + 120 * w.scale, mon.work.x + mon.work.w - 120 * w.scale);
          w.fy = mon.bounds.y + mon.bounds.h + 240 * w.scale;
        }
        sp = w.scale;
        to = standFor(a.at, mon.work, sp, w.fx);
        x0 = w.fx; y0 = w.fy;
        fly = clamp(0.55 + Math.hypot(to.fx - x0, to.fy - y0) / (2600 * sp), 0.6, 1.15);
        b.facing = Math.sign(to.fx - x0) || to.face;
        aloft = w.surface.kind === "air"; // asked again while he's up there: straight on
        w.surface = { kind: "air" }; w.vx = w.vy = 0;
        w.applyPosition(true);
      },
      update(b, t, dt, p) {
        const go = far || aloft ? 0 : UP;
        p.shadow = 0;
        if (t < go) {
          const k = easeOut(seg(t, 0, 0.2));
          p.sy = 1 - 0.16 * k; p.sx = 1 + 0.09 * k; p.lL1 = p.lR1 = -22 * k; p.lL2 = p.lR2 = 44 * k;
          p.aL1 = p.aR1 = 8 - 40 * k; p.aL2 = p.aR2 = 20;
          p.lookX = 0.5; p.pupilX = 0.8; p.pupilY = to.fy < y0 - 80 ? -0.7 : 0; p.lidTilt = -0.4 * k; p.mouth = "flat";
          p.shadow = 1;
          if (t > 0.14) burn(b, p, dt, 0.6);
          return;
        }
        // ---- there
        if (left < 0) {
          const u = seg(t, go, go + fly), e = easeInOut(u);
          if (u < 1) {
            const rise = Math.sin(Math.PI * u) * Math.min(50 * sp, Math.abs(to.fx - x0) * 0.12);
            moveTo(b, x0 + (to.fx - x0) * e, y0 + (to.fy - y0) * e - rise);
            const speed = Math.sin(Math.PI * u), way = Math.sign(to.fx - x0) || 1;
            if (u > 0.6) b.facing = to.face;
            // leaning into it, legs trailing; the finger is out before he arrives
            p.rot = way * 20 * speed * Math.min(1, Math.abs(to.fx - x0) / (200 * sp));
            p.lL1 = -16 - 14 * speed; p.lR1 = -24 - 18 * speed; p.lL2 = 22; p.lR2 = 30;
            p.sy = 1 + 0.05 * speed; p.sx = 1 - 0.03 * speed;
            pointPose(p, to.how, snapIn(seg(u, 0.5, 0.95)), 0, to.down);
            p.lookX = 0.6; p.pupilX = 0.85; p.pupilY = to.how === "up" ? -0.7 : 0; p.mouth = "grin"; p.lidTilt = -0.2;
            burn(b, p, dt, 1);
            return;
          }
          if (arrived < 0) { arrived = t; if (!a.calm) { b.rig.impulse("hair", 1); b.rig.impulse("glasses", 0.6); } b.blinkNow(); }
          // ---- pointing: one clear jab, then a hold that breathes, and a jab now and then
          const h = t - arrived, bob = to.floor ? 0 : Math.sin(h * 2.6) * 3;
          moveTo(b, to.fx, to.fy + bob * sp * (a.calm ? 0.3 : 1));
          if (to.floor) w.surface = { kind: "floor" };
          const jab = a.calm ? 0 : env(h, 0, 0.08, 0.12, 0.34) + (h > 1.6 ? env((h - 1.6) % 2.4, 0, 0.09, 0.14, 0.36) + 0.8 * env((h - 1.6) % 2.4, 0.34, 0.42, 0.46, 0.66) : 0);
          pointPose(p, to.how, 1, jab, to.down);
          if (!to.floor) { p.lL1 = -8 + Math.sin(h * 2.6 - 0.6) * 7; p.lR1 = -16 + Math.sin(h * 2.6 - 1.4) * 8; p.lL2 = 18; p.lR2 = 26; }
          else p.shadow = 1;
          // eyes on it first; then to you ("see?"), the head follows; then back to it
          const you = h > 0.9 ? env((h - 0.9) % 4.2, 0, 0.12, 1.15, 1.3) : 0, youH = h > 0.9 ? env((h - 0.98) % 4.2, 0, 0.18, 1.12, 1.4) : 0;
          p.pupilX = 0.85 * (1 - you); p.pupilY = (to.how === "up" ? -0.75 : to.down / 55) * (1 - you);
          p.lookX = 0.6 * (1 - youH); p.lookY = (to.how === "up" ? -0.4 : 0) * (1 - youH);
          p.head = (to.how === "up" ? -5 : 3) * (1 - youH) - 4 * youH;
          p.mouth = you > 0.5 ? "grin" : "smile"; p.eyeMode = you > 0.8 && h % 4.2 > 1.4 ? "happy" : "normal";
          if (!to.floor) burn(b, p, dt, 0.65, 0.04);
          // your pointer is on it, or it isn't there any more
          if (h > STAY || (h > 0.7 && a.over?.())) {
            left = t; lx = w.fx; ly = w.fy;
            homeX = clamp(lx - to.face * 60 * sp, mon.work.x + w.edgePad(), mon.work.x + mon.work.w - w.edgePad());
          }
          return;
        }
        // ---- and down
        const d = t - left;
        if (d < DOWN && !to.floor) {
          const u = seg(d, 0, DOWN), floor = w.floorY(homeX);
          pointPose(p, to.how, 1 - easeOut(seg(d, 0, 0.3)), 0, to.down);
          moveTo(b, lx + (homeX - lx) * easeInOut(u), ly + (floor - ly) * easeInOut(u));
          p.lL1 = -10; p.lR1 = -18; p.lL2 = 20; p.lR2 = 26; p.rot = -to.face * 6 * Math.sin(Math.PI * u);
          p.mouth = "smile"; p.pupilY = 0.5; p.lookY = 0.3;
          burn(b, p, dt, 0.5 + 0.7 * u);
          return;
        }
        if (landed < 0) {
          landed = t;
          w.surface = { kind: "floor" };
          if (!to.floor) { moveTo(b, homeX, w.floorY(homeX)); b.fx.burst("dust", CX, GROUND - 4, 6, 100); b.rig.impulse("hair", 1); }
        }
        const s = t - landed, sq = to.floor ? 0 : env(s, 0, 0.06, 0.09, 0.4);
        if (to.floor) pointPose(p, to.how, 1 - easeOut(seg(s, 0, 0.3)), 0, to.down);
        p.sy = 1 - 0.13 * sq; p.sx = 1 + 0.08 * sq; p.shadow = 1; p.mouth = "smile";
        return s > 0.42;
      },
      exit(b) {
        w.pin = null;
        if (landed < 0) fallIfAloft(b);
        w.applyPosition();
      },
    };
  });
}
