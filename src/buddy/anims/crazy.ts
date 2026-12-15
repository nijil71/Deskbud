// Stunts: the over-the-top stuff. Jetpack flights with a loop and a superhero landing, a breakdance
// headspin, bouncing round the screen like an old DVD logo (and, eventually, hitting the corner),
// zoomies, ninja smoke-teleports, fireworks, a keyboard on fire, and a full wind-up YEET.
//
// Everything that travels stays inside world.range(), so he keeps clear of the screen's sides like
// everywhere else. Particles are in his box's coordinates: when the box moves we shift them back
// (fx.shift) so smoke and flame trails stay where they were left instead of following him.
import type { Buddy, Action } from "../buddy";
import { arc, bump, clamp, easeIn, easeInOut, easeOut, easeOutBack, env, leave, pick, rand, seg, snapIn, type Pose } from "../pose";
import { armsUp, gait, sit, typing } from "./util";
import { CX, GROUND } from "../rig";

/** The stunts "Go crazy" picks from. `moves` = he travels (not while a bubble with buttons is up). */
export const STUNTS: { name: string; moves: boolean }[] = [
  { name: "rocket", moves: true },
  { name: "headspin", moves: false },
  { name: "dvd", moves: true },
  { name: "zoomies", moves: true },
  { name: "ninja", moves: true },
  { name: "fireworks", moves: false },
];

/** Point (lx, ly) in his own frame (rig px from his feet, y up is negative) → box coordinates,
 *  through the root transform the rig uses (feet translate, rotate, squash, mirror). */
function boxPt(b: Buddy, p: Pose, lx: number, ly: number): [number, number] {
  const f = b.facing < 0 ? -1 : 1;
  const x = lx * p.sx * f, y = ly * p.sy;
  const r = (p.rot * Math.PI) / 180, c = Math.cos(r), s = Math.sin(r);
  return [CX + p.x + x * c - y * s, GROUND + p.y + x * s + y * c];
}

/** Rotate the whole body `deg` about a point `c` rig px above his feet (the rig turns about the feet). */
function pivot(p: Pose, deg: number, c: number) {
  const r = (deg * Math.PI) / 180;
  p.rot += deg;
  p.x += -c * Math.sin(r);
  p.y += c * (Math.cos(r) - 1);
}

/** Move him to (fx, fy) on screen, dragging live particles back so trails stay put. */
function moveTo(b: Buddy, fx: number, fy: number) {
  const w = b.world, s = w.scale;
  b.fx.shift((fx - w.fx) / s, (fy - w.fy) / s);
  w.fx = fx; w.fy = fy;
}

/** He's off the ground when the stunt ends early (dragged off, or something more important):
 *  let gravity have him rather than leave him hanging in the air. */
function fallIfAloft(b: Buddy) {
  const w = b.world;
  if (b.dragging || w.fy >= w.floorY() - 2) { w.surface = { kind: "floor" }; return; }
  w.launch(0, 0);
  setTimeout(() => { if (!b.dragging && b.actionName !== "airborne" && b.actionName !== "dragged") void b.play("airborne", undefined, { force: true }); }, 0);
}

/** Room above his feet on this screen, in screen px (the top of the screen minus his height and a gap). */
function headroom(b: Buddy) {
  const w = b.world, m = w.monitorAt(w.fx).work;
  return Math.max(0, w.fy - m.y - 250 * w.scale);
}

/** A random spot in his walking range, at least `min` screen px from where he is when there's room. */
function farX(b: Buddy, min: number) {
  const [lo, hi] = b.world.range(), x0 = b.world.fx;
  for (let i = 0; i < 8; i++) { const x = rand(lo, hi); if (Math.abs(x - x0) >= min) return x; }
  return x0 - lo > hi - x0 ? lo : hi;
}

/** The superhero landing: knee down, fist on the floor, head bowed; a held key pose. k 0..1. */
function heroKneel(p: Pose, k: number) {
  p.y += 22 * k;
  p.lL1 = 78 * k; p.lL2 = -6 * k + 84 * k;          // front leg: thigh forward, shin down
  p.lR1 = -38 * k; p.lR2 = 96 * k;                  // back leg: knee on the floor
  p.aR1 = 8 + (-26 - 8) * k; p.aR2 = 6 + (8 - 6) * k; // fist down to the floor
  p.aL1 = 8 + (62 - 8) * k; p.aL2 = 6 + (-20 - 6) * k; // other arm out behind for balance
  p.torso = 14 * k; p.head = 10 * k;
  p.lidTilt = -0.55 * k;
}

export function registerCrazy(b: Buddy) {
  // ------------------------------------------------------------ jetpack: up, a loop, superhero landing
  b.register("rocket", (a?: { x?: number; text?: string }): Action => {
    let x0 = 0, y0 = 0, x1 = 0, y1 = 0, hh = 0, dir = 1, landed = false, sputter = 0;
    const T0 = 0.75, T1 = 4.6; // launch, touch-down
    return {
      name: "rocket", dur: 7.2, fps: "high", priority: 3, blend: 0.15, noLook: true, scene: "jetpack",
      enter(b) {
        const w = b.world;
        x0 = w.fx; y0 = w.fy;
        x1 = a?.x !== undefined ? clamp(a.x, ...w.range()) : farX(b, 380 * w.scale);
        y1 = w.floorY(x1);
        dir = Math.sign(x1 - x0) || b.facing;
        hh = Math.max(0, Math.min(headroom(b) - 150 * w.scale, 300 * w.scale)); // the loop climbs 140 more
        w.surface = { kind: "air" };
      },
      update(b, t, dt, p) {
        const w = b.world, s = w.scale;
        const nozzle = (sx: number) => boxPt(b, p, sx * 30, -28);
        const flames = (rate: number, power: number) => {
          for (const sx of [-1, 1]) {
            if (Math.random() > dt * rate) continue;
            const [x, y] = nozzle(sx), r = (p.rot * Math.PI) / 180;
            b.fx.emit("flame", x, y, { vx: -Math.sin(r) * 160 * power + rand(-15, 15), vy: Math.cos(r) * 160 * power, life: 0.3, s: 0.9 * power, s1: 0.2 });
            if (Math.random() < 0.3) b.fx.emit("smoke", x, y + 6, { vx: rand(-20, 20), vy: 30, life: 1.1, s: 0.5, s1: 1.6 });
          }
        };
        if (t < T0) {
          // anticipation: crouch low, arms back, the engines sputter (a cough of smoke, then flame)
          const k = easeOut(seg(t, 0, 0.45));
          p.sy = 1 - 0.18 * k; p.sx = 1 + 0.1 * k; p.y = 4 * k;
          p.lL1 = -22 * k; p.lR1 = -22 * k; p.lL2 = 44 * k; p.lR2 = 44 * k;
          p.aL1 = 8 - 46 * k; p.aR1 = 8 - 46 * k; p.aL2 = 20; p.aR2 = 20;
          p.lidTilt = -0.6 * k; p.mouth = "flat"; p.eyeMode = "normal"; p.lookX = dir * 0.4;
          b.facing = dir;
          sputter += dt;
          if (t > 0.3 && sputter > 0.12) { sputter = 0; flames(60, 0.6); }
          if (t > 0.2 && Math.random() < dt * 6) { const [x, y] = nozzle(pick([-1, 1])); b.fx.emit("smoke", x, y, { vy: 10, life: 0.9, s: 0.4, s1: 1.2 }); }
          return;
        }
        if (t < T1) {
          // the flight: ease across, high arc with a flat top, one loop-the-loop near the top
          const u = seg(t, T0, T1);
          if (!landed && t - dt < T0) { b.fx.burst("dust", CX, GROUND - 4, 8, 120); b.rig.impulse("hair", 1.4); }
          const ux = easeInOut(u);
          const alt = hh * Math.pow(Math.sin(Math.PI * u), 0.55);
          const v = seg(u, 0.38, 0.66), loop = easeInOut(v), R = 70 * s;
          const lx = v > 0 && v < 1 ? R * Math.sin(2 * Math.PI * loop) * dir : 0;
          const ly = v > 0 && v < 1 ? R * (1 - Math.cos(2 * Math.PI * loop)) : 0;
          moveTo(b, x0 + (x1 - x0) * ux + lx, y0 + (y1 - y0) * u - alt - ly);
          // lean into the direction of travel, plus the loop's full turn (about his middle)
          const climb = u < 0.15 ? 1 - u / 0.15 : 0;
          p.rot = dir * (22 - 18 * climb); // straight up off the pad, then leaning into it
          pivot(p, -dir * 360 * loop, 110);
          // superhero flight: one fist forward and up, the other arm tucked; legs trail behind
          p.aR1 = 162; p.aR2 = 8 + Math.sin(t * 30) * 3;
          p.aL1 = -12; p.aL2 = 26;
          p.lL1 = -18 + Math.sin(t * 9) * 6; p.lR1 = -34 + Math.sin(t * 9 + 1.4) * 6; p.lL2 = 22; p.lR2 = 34;
          p.sy = 1.06; p.sx = 0.96; p.shadow = 0;
          p.eyeMode = v > 0.1 && v < 0.9 ? "wide" : "normal"; p.mouth = v > 0.1 && v < 0.9 ? "open" : "grin";
          p.lidTilt = -0.35; p.lookX = dir * 0.6; p.pupilX = dir * 0.8;
          b.facing = dir;
          flames(46, 1);
          // touch-down: braking burn in the last stretch
          if (u > 0.85) flames(40, 1.3);
          return;
        }
        // superhero landing: impact, a held key pose, then rise and dust off
        if (!landed) {
          landed = true;
          moveTo(b, x1, y1);
          w.surface = { kind: "floor" };
          b.fx.ring("dust", CX, GROUND - 2, 12, 170, 0.7);
          b.fx.emit("ring", CX, GROUND, { vy: 0, life: 0.5, s: 1, s1: 6 });
          b.rig.impulse("head", 1.2); b.rig.impulse("hair", 1.6);
          if (a?.text) b.say?.(a.text, { ms: 2800 });
        }
        const lt = t - T1;
        const hit = Math.exp(-lt * 10) * Math.cos(lt * 30) * 0.08;
        const rise = easeInOut(seg(lt, 1.25, 1.85));
        heroKneel(p, 1 - rise);
        p.sy = 1 - hit; p.sx = 1 + hit * 0.6; p.shadow = 1;
        p.eyeMode = lt < 1.2 ? "normal" : "happy"; p.mouth = lt < 1.2 ? "flat" : "grin";
        p.lookY = 0.3 * (1 - rise); p.lookX = 0;
        // dusts off his shoulder after standing up
        if (lt > 1.9) { const k = bump(seg(lt, 1.9, 2.55)); p.aL1 = 8 - 40 * k; p.aL2 = 6 - 100 * k + Math.sin(lt * 26) * 12 * k; p.head = -4 * k; }
      },
      exit(b) {
        if (!landed) fallIfAloft(b);
      },
    };
  });

  // ------------------------------------------------------------ breakdance: drop, headspin, freeze
  b.register("headspin", (a?: { text?: string }): Action => {
    let f0 = 1, spinT = 0, sparkT = 0;
    return {
      name: "headspin", dur: 6.4, fps: "high", priority: 2, blend: 0.15, noLook: true,
      enter(b) { f0 = b.facing; },
      update(b, t, dt, p) {
        p.hat = "cap";
        if (t < 0.55) {
          // anticipation: a little bounce on the spot, then down onto the hands
          const k = easeOut(seg(t, 0.2, 0.55)), bob = Math.sin(t * 22) * 3 * (1 - k);
          p.y = bob + 12 * k; p.sy = 1 - 0.12 * k;
          p.lL2 = 36 * k; p.lR2 = 36 * k; p.lL1 = -12 * k; p.lR1 = -12 * k;
          p.aL1 = 8 + 40 * k; p.aR1 = 8 + 40 * k;
          p.mouth = "grin"; p.lidTilt = -0.4;
          return;
        }
        if (t < 1.05) {
          // over the top onto his head, on an arc
          const u = easeInOut(seg(t, 0.55, 1.05));
          pivot(p, 180 * u * f0, 112);
          p.y -= 30 * arc(u);
          p.lL1 = 40 * u; p.lR1 = -40 * u; p.lL2 = 10; p.lR2 = 10;
          p.aL1 = 150; p.aR1 = 150; p.aL2 = 10; p.aR2 = 10;
          p.eyeMode = "wide"; p.mouth = "open";
          return;
        }
        if (t < 4.75) {
          // the spin: mirror him back and forth (reads as turning), legs in a scissoring V
          const u = seg(t, 1.05, 4.75), speed = 4 + 16 * bump(u);
          spinT += dt * speed;
          b.facing = Math.floor(spinT) % 2 === 0 ? f0 : -f0;
          pivot(p, 180 * f0, 112);
          const sc = Math.sin(t * 6);
          p.lL1 = 42 + sc * 16; p.lR1 = -42 + sc * 16; p.lL2 = 4; p.lR2 = 4;
          p.aL1 = 150 + Math.sin(t * 12) * 8; p.aR1 = 150 - Math.sin(t * 12) * 8; p.aL2 = 14; p.aR2 = 14;
          p.eyeMode = u > 0.3 && u < 0.8 ? "dizzy" : "happy"; p.mouth = "grin"; p.shadow = 0.6;
          sparkT += dt;
          if (sparkT > 0.09 * (12 / speed)) {
            sparkT = 0;
            const a2 = rand(0, Math.PI * 2);
            b.fx.emit(Math.random() < 0.6 ? "zip" : "star", CX + Math.cos(a2) * 70, 300 + Math.sin(a2) * 24, { vx: Math.cos(a2) * 80, vy: -30, life: 0.5, vr: 0, s: 0.8, s1: 0.4 });
          }
          return;
        }
        if (t < 5.2) {
          // pop back onto his feet
          b.facing = f0;
          const u = easeInOut(seg(t, 4.75, 5.2));
          pivot(p, 180 * f0 + 180 * f0 * u, 112);
          p.y -= 34 * arc(u);
          p.lL1 = 30 * (1 - u); p.lR1 = -30 * (1 - u);
          p.aL1 = 150 * (1 - u) + 8 * u; p.aR1 = 150 * (1 - u) + 8 * u;
          if (t - dt < 4.75) b.rig.impulse("hair", 1.2);
          return;
        }
        // the freeze: arms crossed, lean back, a hold (and a nod)
        const k = snapIn(seg(t, 5.2, 5.35)), lt = t - 5.2;
        if (lt < dt * 1.5) { b.fx.burst("dust", CX, GROUND - 4, 5, 80); if (a?.text) b.say?.(a.text, { ms: 2400 }); }
        p.aL1 = -60 * k; p.aL2 = -78 * k; p.aR1 = -50 * k; p.aR2 = -84 * k;
        p.rot = -5 * k * f0; p.torso = -6 * k; p.head = (-8 + 6 * env(lt, 0.4, 0.55, 0.55, 0.75)) * k;
        p.lL1 = 14 * k; p.lR1 = -8 * k;
        p.mouth = "smile"; p.lidTilt = -0.5 * k; p.eyeMode = "normal";
      },
      exit(b) { b.facing = f0; },
    };
  });

  // ------------------------------------------------------------ curled up, bouncing round the screen like an old DVD logo
  b.register("dvd", (a?: { secs?: number }): Action => {
    const R = 100, C = 128; // ball radius and centre height above the feet, rig px
    let vx = 0, vy = 0, spin = 0, lastX = -9, lastY = -9, cornered = -1, go = false, fell = false;
    const maxT = a?.secs ?? 18;
    return {
      name: "dvd", dur: Infinity, fps: "high", priority: 3, blend: 0.12, noLook: true,
      enter(b) { b.world.surface = { kind: "air" }; },
      update(b, t, dt, p) {
        const w = b.world, s = w.scale, m = w.monitorAt(w.fx).work;
        const gap = w.edgePad() + (R - 92) * s; // same 10 px rule, measured from the ball's edge
        const minX = m.x + gap, maxX = m.x + m.w - gap;
        const minY = m.y + R * s + 10, maxY = w.floorY() - R * s;
        // tuck: crouch, knees to chest, arms round them
        const tuck = snapIn(seg(t, 0, 0.35));
        p.lL1 = 118 * tuck; p.lR1 = 104 * tuck; p.lL2 = 150 * tuck; p.lR2 = 140 * tuck;
        p.aL1 = 8 - 20 * tuck; p.aR1 = 8 - 26 * tuck; p.aL2 = 6 - 120 * tuck; p.aR2 = 6 - 112 * tuck;
        p.shadow = 1 - tuck;
        p.mouth = "grin"; p.eyeMode = t < 0.35 ? "squint" : "wide";
        if (t < 0.35) return;
        if (!go) {
          go = true;
          const sp = 300 * s, ang = rand(0.55, 1.0);
          vx = Math.cos(ang) * sp * (Math.random() < 0.5 ? -1 : 1);
          vy = -Math.sin(ang) * sp;
          b.rig.impulse("hair", 1);
        }
        // the payoff nobody ever saw on TV: past halfway, steer the slower axis so the next wall
        // and floor/ceiling arrive at the same moment, i.e. he hits the corner
        const cx = w.fx, cy = w.fy - C * s;
        if (t > maxT * 0.45 && cornered < 0) {
          const tx = vx > 0 ? (maxX - cx) / vx : (minX - cx) / vx;
          const ty = vy > 0 ? (maxY - cy) / vy : (minY - cy) / vy;
          if (tx > 0.5 && ty > 0.5 && Math.abs(tx - ty) > 0.02) {
            if (tx > ty) { const nv = (vx > 0 ? maxX - cx : minX - cx) / ty; if (Math.abs(nv) < Math.abs(vx) * 1.8 && Math.abs(nv) > Math.abs(vx) * 0.5) vx = nv; }
            else { const nv = (vy > 0 ? maxY - cy : minY - cy) / tx; if (Math.abs(nv) < Math.abs(vy) * 1.8 && Math.abs(nv) > Math.abs(vy) * 0.5) vy = nv; }
          }
        }
        let nx = cx + vx * dt, ny = cy + vy * dt, hitX = false, hitY = false;
        if (nx < minX) { nx = minX; vx = Math.abs(vx); hitX = true; }
        if (nx > maxX) { nx = maxX; vx = -Math.abs(vx); hitX = true; }
        if (ny < minY) { ny = minY; vy = Math.abs(vy); hitY = true; }
        if (ny > maxY) { ny = maxY; vy = -Math.abs(vy); hitY = true; }
        if (hitX) lastX = t;
        if (hitY) lastY = t;
        moveTo(b, nx, ny + C * s);
        spin += (Math.hypot(vx, vy) / s / R) * dt * (180 / Math.PI) * Math.sign(vx || 1);
        pivot(p, spin, C);
        if (hitX || hitY) {
          const [hx, hy] = [CX + (hitX ? Math.sign(-vx) * R : 0), GROUND - C + (hitY ? Math.sign(-vy) * R : 0)];
          b.fx.burst("spark", hx, hy, 3, 60);
          b.rig.impulse("hair", 0.8);
        }
        if (cornered < 0 && Math.abs(lastX - lastY) < 0.12 && t > 1) {
          cornered = t;
          b.fx.burst("confetti", CX, GROUND - C, 22, 260);
          b.fx.ring("star", CX, GROUND - C, 10, 180, 1.1);
          b.say?.(pick(["THE CORNER!! 📀", "IT HIT THE CORNER!!", "Corner! Everybody saw that, right?"]), { ms: 3000 });
        }
        if (cornered >= 0) { p.eyeMode = "happy"; p.blush = 0.6; }
        // done: after the corner (a beat to enjoy it), or out of time → uncurl and fall
        if ((cornered >= 0 && t - cornered > 1.2) || t > maxT) {
          fell = true;
          w.launch(vx * 0.25, -260 * s);
          setTimeout(() => { if (!b.dragging) void b.play("airborne", undefined, { force: true }); }, 0);
          return true;
        }
      },
      exit(b) { if (!fell) fallIfAloft(b); },
    };
  });

  // ------------------------------------------------------------ zoomies: flat-out sprints back and forth, then flop
  b.register("zoomies", (a?: { laps?: number }): Action => {
    const laps = a?.laps ?? 5;
    let lap = 0, target = 0, skid = -1, phase = 0, zipT = 0;
    const pickTarget = (b: Buddy) => {
      const [lo, hi] = b.world.range(), x = b.world.fx;
      // the far side, somewhere in its outer third
      return x > (lo + hi) / 2 ? lo + (hi - lo) * rand(0, 0.3) : hi - (hi - lo) * rand(0, 0.3);
    };
    return {
      name: "zoomies", dur: Infinity, fps: "high", priority: 2, blend: 0.1,
      enter(b) { target = pickTarget(b); },
      update(b, t, dt, p) {
        const w = b.world, s = w.scale;
        if (t > 14) return true;
        if (skid >= 0) {
          // sliding to a stop: lean back, heels in, dust; then whip round
          const k = t - skid;
          p.rot = -b.facing * 14 * bump(seg(k, 0, 0.28)); p.torso = -8; p.lL1 = 26; p.lR1 = 14; p.lL2 = 4; p.lR2 = 10;
          p.aL1 = 70; p.aR1 = 90; p.eyeMode = "wide"; p.mouth = "o";
          if (Math.random() < dt * 30) b.fx.emit("dust", CX + b.facing * 16, GROUND - 4, { vx: b.facing * rand(40, 90), vy: -rand(10, 40), life: 0.5, s: 0.6, s1: 1.3 });
          if (k > 0.28) {
            skid = -1; lap++;
            if (lap >= laps) { setTimeout(() => { if (b.actionName === "") void b.play("pant", undefined, { force: true }); }, 0); return true; }
            target = pickTarget(b);
          }
          return;
        }
        const d = target - w.fx;
        if (Math.abs(d) < 4 * s) { skid = t; return; }
        b.facing = Math.sign(d);
        const v = 760 * s * clamp(Math.abs(d) / (120 * s), 0.5, 1);
        const step = Math.min(Math.abs(d), v * dt);
        moveTo(b, w.fx + Math.sign(d) * step, w.fy);
        phase += (step / s / 30) * Math.PI;
        gait(p, phase, 1.9);
        p.torso = 16; p.rot = b.facing * 6; p.y -= Math.abs(Math.sin(phase)) * 6;
        p.mouth = "tongue"; p.eyeMode = "wide"; p.aL2 += 60; p.aR2 += 60;
        zipT += dt;
        if (zipT > 0.05) {
          zipT = 0;
          b.fx.emit("zip", CX - b.facing * rand(40, 80), rand(220, 330), { vx: -b.facing * 30, vy: 0, life: 0.3, vr: 0, s: rand(0.8, 1.4), s1: 0.3 });
          if (Math.random() < 0.4) b.fx.emit("dust", CX - b.facing * 14, GROUND - 4, { vx: -b.facing * 40, vy: -16, life: 0.5, s: 0.6, s1: 1.2 });
        }
      },
    };
  });

  // ------------------------------------------------------------ ninja: poof, gone, poof somewhere else (three times)
  b.register("ninja", (): Action => {
    const HOP = 1.25, N = 3;
    let jumps: number[] = [], done = -1;
    return {
      name: "ninja", dur: 0.9 + HOP * N + 1.8, fps: "high", priority: 2, blend: 0.12,
      enter(b) {
        const [lo, hi] = b.world.range();
        jumps = Array.from({ length: N }, () => rand(lo, hi));
      },
      update(b, t, dt, p) {
        const w = b.world;
        // a beat of ninja stance first: low, hand up at his face with two fingers raised
        const stance = (k: number) => {
          p.y = 10 * k; p.sy = 1 - 0.08 * k; p.lL1 = 22 * k; p.lR1 = -26 * k; p.lL2 = 30 * k; p.lR2 = 34 * k;
          p.aR1 = 8 + (-30 - 8) * k; p.aR2 = 6 + (-118 - 6) * k; p.aL1 = 8 + (50 - 8) * k; p.aL2 = 6 + (-40 - 6) * k;
          p.lidTilt = -0.7 * k; p.eyeMode = "normal"; p.mouth = "flat";
        };
        if (t < 0.9) { stance(snapIn(seg(t, 0, 0.3))); return; }
        const i = Math.floor((t - 0.9) / HOP), lt = (t - 0.9) % HOP;
        if (i < N) {
          // poof (0) → gone → poof (0.55) somewhere else, landing in the stance
          const gone = lt > 0.08 && lt < 0.55;
          if (lt < dt * 1.5) { b.fx.ring("smoke", CX, GROUND - 70, 9, 90, 0.8); b.fx.emit("spark2", CX, GROUND - 120, { vy: -40, life: 0.4 }); }
          if (gone && w.fx !== jumps[i]) moveTo(b, jumps[i], w.fy);
          if (lt >= 0.55 && lt - dt < 0.55) { b.fx.ring("smoke", CX, GROUND - 70, 9, 90, 0.8); b.facing = pick([-1, 1]); }
          const k = lt < 0.08 ? 1 - lt / 0.08 : gone ? 0 : easeOutBack(seg(lt, 0.55, 0.75));
          p.sx = p.sy = Math.max(0.001, k);
          p.shadow = k;
          stance(1);
          p.sx = p.sy = Math.max(0.001, k);
          if (lt >= 0.55 && lt < 0.75) b.rig.impulse("hair", 0.3);
          return;
        }
        // finale: a bow
        if (done < 0) { done = t; b.say?.(pick(["Ninja vanish 🥷", "You saw nothing.", "…was I ever here?"]), { ms: 2400 }); }
        const k = bump(seg(t - done, 0.2, 1.6));
        p.torso = 30 * k; p.head = 14 * k; p.aL1 = 8 - 30 * k; p.aR1 = 8 - 30 * k; p.aL2 = -60 * k; p.aR2 = -60 * k;
        p.eyeMode = k > 0.4 ? "closed" : "normal";
      },
    };
  });

  // ------------------------------------------------------------ fireworks: light the fuses, cover the ears, ooh, aah
  b.register("fireworks", (a?: { text?: string; n?: number }): Action => {
    const at = [1.1, 1.8, 2.5, 3.0, 3.3].slice(0, a?.n ?? 5);
    const rockets: { x: number; y: number; vx: number; vy: number; t: number; fuse: number; kind: "confetti" | "star" | "spark2" }[] = [];
    let fired = 0, lastBoom = -9;
    return {
      name: "fireworks", dur: 6.8, fps: "high", priority: 2, blend: 0.15,
      enter(b) { if (a?.text) b.say?.(a.text, { ms: 4000 }); },
      update(b, t, dt, p) {
        const f = b.facing;
        // launch tube beside him; each rocket goes up with a sparkling trail and bursts in a ring
        while (fired < at.length && t >= at[fired]) {
          rockets.push({ x: CX + f * 70, y: GROUND - 10, vx: rand(-60, 60) - f * 20, vy: -rand(380, 470), t: 0, fuse: rand(0.62, 0.78), kind: pick(["confetti", "star", "spark2"]) });
          fired++;
        }
        for (const r of rockets) {
          if (r.t < 0) continue;
          r.t += dt; r.x += r.vx * dt; r.y += r.vy * dt; r.vy += 260 * dt;
          if (Math.random() < 0.7) b.fx.emit("spark", r.x, r.y, { vy: 30, life: 0.35, s: 0.5, s1: 0.1 });
          if (r.t >= r.fuse) {
            r.t = -1; lastBoom = t;
            b.fx.ring(r.kind, r.x, r.y, r.kind === "confetti" ? 16 : 11, rand(110, 150), 1.3);
            b.fx.emit("ring", r.x, r.y, { vy: 0, life: 0.35, s: 0.5, s1: 3 });
          }
        }
        // him: kneel and light (0–1.0), hop back covering his ears, then watch, flinching at each boom
        const light = 1 - easeInOut(seg(t, 0.95, 1.2));
        if (t < 1.2) {
          const k = easeOut(seg(t, 0, 0.35)) * light;
          p.y = 14 * k; p.torso = 18 * k; p.lL1 = 40 * k; p.lL2 = 70 * k; p.lR1 = -20 * k; p.lR2 = 80 * k;
          p.aR1 = 8 + (-60 - 8) * k; p.aR2 = 6 + (10 - 6) * k; p.propR = k > 0.6 ? "wand" : "";
          p.lookX = f * 0.5; p.lookY = 0.5; p.mouth = "flat";
          if (t > 0.5 && Math.random() < dt * 30) b.fx.emit("spark", CX + f * 66, GROUND - 14, { vx: rand(-40, 40), vy: -rand(20, 60), life: 0.3, s: 0.5 });
          return;
        }
        const back = easeOut(seg(t, 1.2, 1.5));
        const ears = 1 - easeInOut(seg(t, 3.9, 4.3));
        p.y = -18 * arc(seg(t, 1.2, 1.5));
        armsUp(p, ears, -40); // hands clamped over his ears
        p.lookY = -0.7 * back; p.pupilY = -0.9; p.lookX = f * 0.3;
        const flinch = Math.exp(-(t - lastBoom) * 9);
        p.sy = 1 - 0.05 * flinch; p.head = -6 * back + 4 * flinch;
        p.eyeMode = flinch > 0.4 ? "squint" : "wide"; p.mouth = flinch > 0.4 ? "grin" : "o";
        if (t > 4.3) {
          // the finale was good: cheer
          const k = snapIn(seg(t, 4.3, 4.55)) * (1 - leave(seg(t, 6.3, 6.8)));
          armsUp(p, k, 10); p.y = -10 * arc(((t - 4.3) * 2.2) % 1) * k;
          p.eyeMode = "happy"; p.mouth = "grin";
        }
      },
    };
  });

  // ------------------------------------------------------------ you're typing so fast the laptop catches fire
  b.register("onFire", (a?: { text?: string }): Action => ({
    name: "onFire", dur: 5.5, fps: "high", priority: 1, blend: 0.2, scene: "laptop",
    enter(b) { if (a?.text) b.say?.(a.text, { ms: 3200 }); },
    update(b, t, dt, p) {
      sit(p, t, 0.6);
      const pump = env(t, 3.4, 3.6, 4.3, 4.6);
      typing(p, t, 2.6);
      if (pump > 0) { p.aR1 = 8 + (150 - 8) * pump; p.aR2 = 6 + (20 - 6) * pump; p.mouth = "grin"; p.eyeMode = "happy"; p.lookY = -0.2 * pump; }
      else { p.mouth = "o"; p.eyeMode = "wide"; p.lidTilt = -0.3; }
      p.y += Math.sin(t * 40) * 0.8; // vibrating with the speed
      // flames lick up off both ends of the keyboard, out beside him (not over his face)
      if (Math.random() < dt * 24) { const side = Math.random() < 0.5 ? -1 : 1; b.fx.emit("flame", CX + side * rand(34, 50), GROUND - 26, { vx: side * rand(10, 40), vy: -rand(60, 100), life: 0.6, s: rand(0.8, 1.2), s1: 0.2, wob: 24 }); }
      if (Math.random() < dt * 3) { const side = Math.random() < 0.5 ? -1 : 1; b.fx.emit("smoke", CX + side * rand(70, 90), GROUND - 60, { vx: side * 20, vy: -40, life: 1.2, s: 0.4, s1: 1.4 }); }
      if (Math.random() < dt * 2.5) b.fx.emit("sweat", CX + rand(40, 60) * (Math.random() < 0.5 ? -1 : 1), 120, { vy: 20, g: 200, life: 0.7, s: 0.8 });
    },
  }));

  // ------------------------------------------------------------ the full wind-up YEET (what he does with your file before the Recycle Bin)
  b.register("yeet", (a?: { prop?: string; text?: string; onRelease?: () => void }): Action => {
    let thrown = false;
    const prop = a?.prop ?? "paper";
    return {
      name: "yeet", dur: 3.0, fps: "high", priority: 3, blend: 0.12,
      update(b, t, _dt, p) {
        const f = b.facing;
        // wind-up: lean way back, arm cocked behind him, weight on the back foot, a squint
        const wind = easeInOut(seg(t, 0.1, 0.85)), whip = easeIn(seg(t, 0.85, 1.0)), follow = 1 - easeInOut(seg(t, 1.5, 2.2));
        if (t < 0.85) {
          p.propR = prop;
          p.rot = -10 * wind * f; p.torso = -14 * wind; p.lL1 = 22 * wind; p.lR1 = -30 * wind; p.lR2 = 30 * wind;
          p.aR1 = 8 + (-160 - 8) * wind; p.aR2 = 6 + (40 - 6) * wind;
          p.aL1 = 8 + (70 - 8) * wind; p.aL2 = 6 + (-50 - 6) * wind; // the other hand aims
          p.lidTilt = -0.7 * wind; p.mouth = "flat"; p.lookX = f * 0.5;
          return;
        }
        // the throw: arm over the top, body lunges, release at the top of the arc
        if (!thrown && t >= 0.95) {
          thrown = true;
          const [hx, hy] = boxPt(b, p, 30, -160);
          b.fx.emit("doc", hx, hy, { vx: f * 520, vy: -360, g: 520, vr: f * 900, life: 1.3, s: 1.1, s1: 0.5 });
          b.fx.emit("bang", hx + f * 30, hy - 30, { vy: -50, life: 0.7, s: 1.3 });
          b.rig.impulse("hair", 1.4);
          a?.onRelease?.();
          if (a?.text !== "") b.say?.(a?.text ?? "YEET! 🗑️", { ms: 2200 });
        }
        p.propR = thrown ? "" : prop;
        const lunge = Math.max(whip, 0) * follow;
        p.rot = 12 * lunge * f; p.torso = 18 * lunge; p.lL1 = 30 * lunge; p.lR1 = -36 * lunge; p.lL2 = 20 * lunge; p.lR2 = 20 * lunge;
        p.aR1 = whip < 1 ? -160 + 300 * whip : 140 - 170 * easeOut(seg(t, 1.0, 1.4)); p.aR2 = 10;
        p.aL1 = 8 + 30 * follow; p.aL2 = 6;
        p.mouth = t < 1.6 ? "open" : "smile"; p.eyeMode = t < 1.6 ? "wide" : "normal";
        // then shade his eyes and watch it go
        if (t > 1.9) { const k = bump(seg(t, 1.9, 3.0)); p.aL1 = 8 + 128 * k; p.aL2 = 6 + 50 * k; p.lookX = f * 0.8 * k; p.lookY = -0.4 * k; p.mouth = "smile"; }
      },
    };
  });
}
