// Core locomotion & physical reactions.
import type { Buddy, Action } from "../buddy";
import { arc, bump, clamp, easeInOut, easeOut, env, leave, rand, seg, snapIn, Spring, type Pose } from "../pose";
import { gait, gaitPlanted, sit, armsCrossed } from "./util";
import { CX, SIT_Y } from "../rig";
import { LEG, legIK } from "../legs";

export function registerCore(b: Buddy) {
  // ------------------------------------------------------------ idle (standing)
  const idle = (a?: { dur?: number }): Action => {
    // Standing, as a moving hold. He's never symmetrical: his weight sits on one leg (that hip
    // drops, the other knee softens, the chest and head lean back over it), and the arms hang
    // differently. Every few seconds the weight moves to the other leg as one event: the hips go
    // first, the chest follows, the head arrives last. Fidgets are poses with a hold, not waves:
    // snap into the pose, hold it with a little life, then let go.
    const hip = new Spring(0, 30, 11), chest = new Spring(0, 18, 8.5), nod = new Spring(0, 12, 7);
    let side = Math.random() < 0.5 ? -1 : 1, nextShift = rand(3, 7);
    let fidget = "", lastFidget = "", fidgetT = 0, hold = 2, quietFor = rand(3, 6);
    return {
      name: "idle", dur: a?.dur ?? Infinity, fps: "idle", priority: 0,
      enter() { hip.x = side; chest.x = side; nod.x = side; },
      update(_b, t, dt, p) {
        nextShift -= dt;
        if (nextShift < 0 && !fidget) { side = Math.random() < 0.8 ? -side : side * 0.35; nextShift = rand(4, 9); }
        const h = hip.step(side, dt), c = chest.step(side, dt), n = nod.step(side, dt);
        // + side: weight on his right leg (screen right when facing right)
        p.rot = h * 1.6;
        p.torso = -c * 2.2;
        p.head = -n * 2.5 + 1.5; // and a slight tilt of his own, so he never stands bolt upright
        p.lL1 = Math.max(0, h) * 7; p.lL2 = Math.max(0, h) * 11;   // free leg: knee bends
        p.lR1 = Math.min(0, h) * 7; p.lR2 = Math.max(0, -h) * 11;
        // the arms aren't twins: different hang, and the free side's hand drifts a little forward
        p.aL1 = 10 + c * 1.5; p.aL2 = 4;
        p.aR1 = 6 - c * 1.5; p.aR2 = 12;

        quietFor -= dt;
        if (!fidget && quietFor < 0) {
          const pool = ["toe", "cross", "behind", "scratch", "hips"].filter((f) => f !== lastFidget);
          fidget = pool[(Math.random() * pool.length) | 0]; lastFidget = fidget;
          fidgetT = 0; hold = rand(1.4, 2.8);
        }
        if (!fidget) return;
        fidgetT += dt;
        const ft = fidgetT, IN = 0.38, OUT = 0.55, end = IN + hold + OUT;
        // the two arms don't arrive together: the leading one is ~0.08 s ahead
        const k = env(ft, 0, IN, IN + hold, end), k2 = env(ft, 0.08, IN + 0.08, IN + hold - 0.06, end);
        const mix = (v: number, to: number, w: number) => v + (to - v) * w;
        if (fidget === "toe") {
          // weight back, free foot scuffs the floor twice, then the toe taps
          p.lR1 = mix(p.lR1, -12, k); p.lR2 = mix(p.lR2, 26, k) + Math.max(0, Math.sin(Math.max(0, ft - IN) * 8)) * 9 * k;
          p.head += 4 * k2; p.lookY += 0.35 * k2; p.pupilY += 0.6 * k2;
        }
        if (fidget === "cross") {
          p.aL1 = mix(p.aL1, -60, k); p.aL2 = mix(p.aL2, -78, k);
          p.aR1 = mix(p.aR1, -50, k2); p.aR2 = mix(p.aR2, -84, k2);
          p.torso -= 2.5 * k; p.head -= 3 * k2; p.lidTilt = -0.15 * k2; // a little "well?"
        }
        if (fidget === "behind") {
          // hands clasped behind: chest out, chin up, rocks once onto his toes
          p.aL1 = mix(p.aL1, -22, k); p.aL2 = mix(p.aL2, 22, k);
          p.aR1 = mix(p.aR1, -18, k2); p.aR2 = mix(p.aR2, 26, k2);
          const rock = env(ft, IN + 0.3, IN + 0.6, IN + 0.8, IN + 1.2);
          p.y -= 3 * rock; p.sy *= 1 + 0.02 * rock; p.torso += 3 * k; p.head -= 3 * k2;
        }
        if (fidget === "hips") {
          p.aL1 = mix(p.aL1, 30, k); p.aL2 = mix(p.aL2, -70, k);
          p.aR1 = mix(p.aR1, 30, k2); p.aR2 = mix(p.aR2, -70, k2);
          p.rot += side * 1.5 * k; p.head += side * 3 * k2;
        }
        if (fidget === "scratch") {
          // the head tilts first, then the hand comes up; the forearm scratches only once it's there
          const hk = env(ft, 0, 0.25, IN + hold, end + 0.1);
          p.head -= 7 * hk;
          p.aR1 = mix(p.aR1, 120, k2);
          p.aR2 = mix(p.aR2, 22 + (ft > IN ? Math.sin(ft * 20) * 10 : 0), k2);
          if (k2 > 0.6) p.eyeMode = "squint";
        }
        if (ft > end) { fidget = ""; quietFor = rand(4, 9); }
      },
    };
  };
  b.register("idle", idle);
  // Stands still while the right-click menu is open. The menu lives in his window, so if he
  // walked off it would slide away from under your cursor. Outranks walks and hobbies, not alerts.
  b.register("menuHold", (): Action => ({ ...idle(), name: "menuHold", priority: 3 }));

  // ------------------------------------------------------------ sit on ledge (taskbar/window)
  // Sitting down is an action of its own, not a slide: a lean forward as counterweight while the
  // knees bend, a drop that speeds up into the seat, a little bump on contact, then the legs swing
  // out over the edge and he sits back. Standing up (when the sit has a length) runs it in reverse:
  // lean forward, push off the knees, rise, settle. Seated, the legs swing in bouts, not forever.
  b.register("sit", (a?: { dur?: number }): Action => {
    const dur = a?.dur ?? Infinity, UP = 0.75;
    let seated = false, bout = 1, nextBout = rand(3, 7);
    const swing = new Spring(1, 6, 4.9);
    return {
      name: "sit", dur, fps: "idle", priority: 0, blend: 0.15,
      enter(b) { seated = b.pose.y > SIT_Y * 0.6; }, // already sitting (after reading, a nap…): no sit-down
      update(_b, t, dt, p) {
        nextBout -= dt;
        if (nextBout < 0) { bout = bout > 0.5 ? 0.12 : 1; nextBout = bout > 0.5 ? rand(4, 9) : rand(2, 5); }
        swing.step(bout, dt);
        const td = seated ? 9 : t; // time into the sit-down
        const tu = t - (dur - UP);  // time into standing up (< 0: not yet)
        // s: how far down the hips are (0 standing … 1 on the ledge); out: legs dangling (vs. squatting)
        let s: number, out: number, lean: number;
        if (tu > 0) {
          const rise = snapIn(seg(tu, 0.22, 0.6));
          s = 1 - rise; out = 1 - snapIn(seg(tu, 0.05, 0.3)); lean = 9 * env(tu, 0, 0.2, 0.4, UP);
        } else {
          s = leave(seg(td, 0.12, 0.46)); out = snapIn(seg(td, 0.42, 0.75));
          lean = 6 * env(td, 0, 0.16, 0.3, 0.62) - 2 * env(td, 0.5, 0.75, 9, 10);
        }
        sit(p, t, (0.25 + 0.75 * swing.x) * out);
        const sitL1 = p.lL1, sitL2 = p.lL2, sitR1 = p.lR1, sitR2 = p.lR2;
        const drop = SIT_Y * s;
        p.y += drop - SIT_Y;
        // feet planted while the hips are on their way down (or up)
        const [q1, q2] = legIK(4, 2 * LEG - Math.min(drop, 2 * LEG - 5));
        const mix = (x: number, y: number) => x + (y - x) * out;
        p.lL1 = mix(q1, sitL1); p.lL2 = mix(q2, sitL2); p.lR1 = mix(q1 - 3, sitR1); p.lR2 = mix(q2, sitR2);
        p.shadow = 1 - s;
        // a little bump as he lands on the seat
        const land = td - 0.46;
        const sq = !seated && tu <= 0 && land > 0 ? Math.exp(-land * 12) * Math.cos(land * 18) * 0.05 : 0;
        p.sy *= 1 - sq; p.sx *= 1 + sq * 0.7;
        p.torso = lean;
        // arms reach forward for balance on the way down, then hands rest on the knees
        const reach = tu > 0 ? env(tu, 0, 0.15, 0.35, 0.6) : env(td, 0.05, 0.2, 0.35, 0.65);
        const knees = Math.max(out, tu > 0 ? 1 - seg(tu, 0.35, 0.6) : 0);
        p.aL1 = 10 + (-6 - 10) * knees - 20 * reach; p.aL2 = 4 + (-30 - 4) * knees - 10 * reach;
        p.aR1 = 6 + (-6 - 6) * knees - 26 * reach; p.aR2 = 12 + (-30 - 12) * knees - 10 * reach;
        p.head += 4 * reach; p.lookY += 0.3 * reach;
      },
    };
  });

  // ------------------------------------------------------------ walk / run to a screen x
  // Starts with a beat of weight shift, leans into the acceleration (low-passed, so it reads as
  // weight rather than jitter), slows into the stop and leans back as he catches himself.
  b.register("walk", (a: { x: number; run?: boolean; maxT?: number }): Action => {
    let phase = 0, paused = 0, held = 0, lastV = 0;
    const speed = a.run ? 190 : 72; // css px / s
    const stride = a.run ? 26 : 18;
    const lean = new Spring(0, 40, 12.6);
    return {
      name: a.run ? "run" : "walk", dur: Infinity, fps: "high", priority: 1, blend: 0.18,
      update(b, t, dt, p) {
        const w = b.world;
        const [lo, hi] = w.range();
        const target = clamp(a.x, lo, hi);
        const d = target - w.fx;
        if (Math.abs(d) < 3 * w.scale || t - paused >= (a.maxT ?? 30) || paused > 60) return true;
        // the pointer is on him: he stops and waits until it moves off (time doesn't count against maxT)
        if (b.cursorOver()) { paused += dt; held = 0; return; }
        b.facing = Math.sign(d);
        if (t > 0.1) held = Math.min(1, held + dt * (a.run ? 3 : 3.5));
        const brake = clamp(Math.abs(d) / w.scale / (a.run ? 70 : 30), 0.35, 1);
        const v = speed * b.mood.pace * easeInOut(held) * brake;
        const step = Math.min(Math.abs(d), v * w.scale * dt);
        w.fx += Math.sign(d) * step;
        const acc = (v - lastV) / Math.max(dt, 1e-3); lastV = v;
        lean.step(clamp(acc / (a.run ? 500 : 220), -1, 1), dt);
        phase += (step / w.scale / stride) * Math.PI;
        gaitPlanted(p, phase, stride, a.run, Math.min(1, v / (speed * 0.6)));
        p.torso += lean.x * (a.run ? 7 : 5);
        // the first beat: weight goes onto the back foot before the first step
        const ant = env(t, 0, 0.08, 0.1, 0.25);
        p.torso -= 3 * ant; p.sy *= 1 - 0.02 * ant;
        if (a.run) { p.torso += 9; p.mouth = "open"; p.aL2 += 50; p.aR2 += 50; }
        // little dust puffs when running
        if (a.run && Math.random() < dt * 8) b.fx.emit("dust", CX + p.x - b.facing * 14, 352, { vx: -b.facing * 30, vy: -14, life: 0.5, s: 0.6, s1: 1.2 });
      },
    };
  });

  // ------------------------------------------------------------ jump to a point (e.g. a window top)
  // quick: a small hop with a short crouch and no dust (stepping up onto the taskbar again)
  b.register("jumpTo", (a: { x: number; y: number; onLand?: () => void; quick?: boolean }): Action => {
    let sx = 0, sy = 0, T = 0.8, launched = false;
    return {
      name: "jumpTo", dur: Infinity, fps: "high", priority: 3, blend: 0.12,
      enter(b) {
        sx = b.world.fx; sy = b.world.fy; b.facing = Math.sign(a.x - sx) || b.facing; b.world.surface = { kind: "air" };
        T = a.quick ? 0.4 : clamp(0.55 + Math.hypot(a.x - sx, a.y - sy) / b.world.scale / 1400, 0.6, 1.05);
      },
      update(b, t, _dt, p) {
        const w = b.world;
        const crouch = a.quick ? 0.12 : 0.28;
        if (t < crouch) { // anticipation
          const k = easeOut(t / crouch);
          p.sy = 1 - 0.16 * k; p.sx = 1 + 0.1 * k;
          p.lL2 = 40 * k; p.lR2 = 40 * k; p.lL1 = -20 * k; p.lR1 = -20 * k;
          p.aL1 = 8 - 30 * k; p.aR1 = 8 - 30 * k; p.eyeMode = "squint"; p.mouth = "flat";
          return;
        }
        if (!launched) { launched = true; if (!a.quick) b.fx.burst("dust", CX, 352, 5, 60); }
        const k = Math.min(1, (t - crouch) / T);
        const apex = a.quick ? (sy - a.y) * 0.3 + 24 * w.scale : Math.max(90 * w.scale, (sy - a.y) * 0.35 + 60 * w.scale);
        w.fx = sx + (a.x - sx) * k;
        w.fy = sy + (a.y - sy) * k - apex * 4 * k * (1 - k);
        // stretch with vertical speed (fastest at take-off and landing, round at the top), keeping
        // his volume (sx = 1/√sy); it used to switch 14 % → 4 % in one frame at the apex
        const sp = Math.abs(1 - 2 * k);
        p.sy = 1 + 0.15 * sp; p.sx = 1 / Math.sqrt(p.sy);
        // spring out of the crouch into the air pose over 0.12 s instead of in a single frame
        const go = easeOut(Math.min(1, (t - crouch) / 0.12)), from = (a: number, b: number) => a + (b - a) * go;
        p.lL1 = from(-20, 18); p.lR1 = from(-20, -10); p.lL2 = from(40, 30); p.lR2 = from(40, 50);
        p.aL1 = from(-22, 150); p.aR1 = from(-22, 150); p.aL2 = 20; p.aR2 = 20;
        p.mouth = "open"; p.eyeMode = "wide";
        p.torso = 6;
        if (k >= 1) { a.onLand?.(); return true; }
      },
      exit(b) { b.play("land", { impact: 900 }, { force: true }); },
    };
  });

  // ------------------------------------------------------------ airborne (thrown / fell)
  b.register("airborne", (): Action => {
    const legs = new Spring(0, 40, 4);
    return {
      name: "airborne", dur: Infinity, fps: "high", priority: 5, blend: 0.08, noLook: true,
      update(b, t, dt, p) {
        const w = b.world;
        const still = w.stepAir(dt);
        const vy = w.vy / w.scale, vx = w.vx / w.scale;
        if (Math.abs(vx) > 20) b.facing = Math.sign(vx);
        legs.step(clamp(vy / 30, -30, 30), dt);
        p.rot = clamp(vx / 40, -25, 25);
        p.sy = 1 + clamp(Math.abs(vy) / 4000, 0, 0.12); p.sx = 1 / p.sy;
        p.aL1 = 140 + Math.sin(t * 18) * 25; p.aR1 = 140 + Math.sin(t * 18 + 1.5) * 25;
        p.aL2 = 20; p.aR2 = 20;
        p.lL1 = 20 + legs.x + Math.sin(t * 15) * 15; p.lR1 = -10 - legs.x + Math.sin(t * 15 + 2) * 15;
        p.lL2 = 30; p.lR2 = 30;
        p.eyeMode = vy > 300 ? "wide" : "normal"; p.mouth = vy > 300 ? "yawn" : "open";
        p.pupilY = -0.8; p.lookY = -0.3;
        if (!still) return true; // landing is played from world.onLand
      },
    };
  });

  // ------------------------------------------------------------ landing squash
  b.register("land", (a?: { impact?: number }): Action => {
    const imp = clamp((a?.impact ?? 600) / 2200, 0.15, 1);
    return {
      name: "land", dur: 0.55, fps: "high", priority: 4, blend: 0.04,
      enter(b) { b.fx.burst("dust", CX - 16, 352, 3, 50 * imp + 20); b.fx.burst("dust", CX + 16, 352, 3, 50 * imp + 20); },
      update(_b, t, _dt, p) {
        const k = t / 0.55;
        const sq = Math.exp(-k * 6) * Math.cos(k * 14) * 0.28 * imp;
        p.sy = 1 - sq; p.sx = 1 + sq * 0.8;
        p.lL2 = 40 * imp * (1 - k); p.lR2 = 40 * imp * (1 - k); p.lL1 = -10 * imp * (1 - k); p.lR1 = -10 * imp * (1 - k);
        p.aL1 = 60 * imp * (1 - k) + 8; p.aR1 = 60 * imp * (1 - k) + 8;
        p.eyeMode = k < 0.4 ? "squint" : "normal";
        p.mouth = k < 0.4 ? "flat" : "o";
      },
    };
  });

  // ------------------------------------------------------------ being dragged
  b.register("dragged", (): Action => {
    const sw = new Spring(0, 50, 3.5);
    let lastX = 0;
    return {
      name: "dragged", dur: Infinity, fps: "high", priority: 9, blend: 0.1, noLook: true,
      enter(b) { lastX = b.world.fx; },
      update(b, t, dt, p) {
        const v = (b.world.fx - lastX) / b.world.scale / Math.max(dt, 0.001);
        lastX = b.world.fx;
        const s = sw.step(clamp(-v / 25, -40, 40), dt);
        // hanging from the scruff: whole body pendulum + dangling limbs
        p.y = -8; p.rot = s * 0.6; p.sy = 1.05; p.sx = 0.96;
        p.lL1 = s * 0.6 + Math.sin(t * 6) * 8; p.lR1 = s * 0.6 + Math.sin(t * 6 + 2) * 8;
        p.lL2 = 18 + Math.sin(t * 7) * 10; p.lR2 = 18 + Math.sin(t * 7 + 1) * 10;
        p.aL1 = 30 + s * 0.5 + Math.sin(t * 5) * 6; p.aR1 = 30 - s * 0.5 + Math.sin(t * 5 + 1) * 6;
        p.aL2 = 20; p.aR2 = 20;
        p.head = -s * 0.3;
        p.eyeMode = Math.abs(v) > 600 ? "dizzy" : "wide"; p.mouth = Math.abs(v) > 300 ? "wavy" : "o";
        p.pupilY = 0.6; p.shadow = 0.4;
      },
    };
  });

  // ------------------------------------------------------------ dizzy after a hard landing
  b.register("dizzy", (): Action => ({
    name: "dizzy", dur: 2.6, fps: "high", priority: 3, noLook: true,
    update(b, t, _dt, p) {
      p.rot = Math.sin(t * 5) * 6; p.head = Math.sin(t * 5 + 1) * 10;
      p.headX = Math.cos(t * 5) * 3;
      p.eyeMode = "dizzy"; p.mouth = "wavy";
      p.aL1 = 30 + Math.sin(t * 5) * 10; p.aR1 = 30 - Math.sin(t * 5) * 10;
      p.lL1 = Math.sin(t * 5) * 6; p.lR1 = -Math.sin(t * 5) * 6;
      if (Math.floor(t * 4) !== Math.floor((t - 0.016) * 4) && t < 2) {
        const hc = b.headPos(); const a = t * 5;
        b.fx.emit("star", hc.x + Math.cos(a) * 50, hc.y - 70 + Math.sin(a) * 10, { vx: -Math.sin(a) * 60, vy: -10, life: 0.8, vr: 200, s: 0.9 });
      }
    },
  }));

  // ------------------------------------------------------------ look around (curious)
  // Gaze order, as a person does it: the eyes dart first and hold, the head follows a beat later and
  // cushions in, the chest turns last and least. A blink as the head starts to turn. Each look is
  // held long enough to read.
  b.register("lookAround", (): Action => {
    const looks = [{ at: 0.15, x: -1 }, { at: 1.25, x: 1 }, { at: 2.45, x: 0 }].map((l) => ({ ...l, x: l.x * (0.85 + Math.random() * 0.15) }));
    let blinked = 0;
    return {
      name: "lookAround", dur: 3.3, fps: "mid", priority: 1, noLook: true,
      update(b, t, _dt, p) {
        let eye = 0, head = 0, chest = 0;
        for (let i = 0; i < looks.length; i++) {
          const l = looks[i], from = i ? looks[i - 1].x : 0;
          if (t < l.at) break;
          eye = from + (l.x - from) * snapIn((t - l.at) / 0.09);
          head = from + (l.x - from) * snapIn((t - l.at - 0.07) / 0.42);
          chest = from + (l.x - from) * snapIn((t - l.at - 0.16) / 0.55);
          if (blinked <= i && t > l.at + 0.05) { blinked = i + 1; b.blinkNow(); }
        }
        p.pupilX = eye; p.lookX = head * 0.75; p.head = head * 7 - 1; p.torso = -chest * 2.5;
        p.lookY = -0.08; p.pupilY = -0.15;
        // hands clasped behind his back, unhurried
        p.aL1 = -22; p.aL2 = 22; p.aR1 = -18; p.aR2 = 26;
        p.rot = chest * 0.8;
      },
    };
  });

  // ------------------------------------------------------------ turn & idle on the spot
  b.register("turn", (): Action => ({
    name: "turn", dur: 0.4, fps: "high", priority: 1,
    // a blink as the head swings round (it hides the flip), a little dip, a hop on a gravity arc and
    // a small landing squash; legs not twinned
    enter(b) { b.blinkNow(); b.facing = -b.facing; },
    update(_b, t, _dt, p) {
      const dip = env(t, 0, 0.06, 0.07, 0.13);
      const u = seg(t, 0.09, 0.29), air = t > 0.09 && t < 0.29 ? arc(u) : 0;
      const l = t - 0.29, sq = l > 0 ? Math.exp(-l * 14) * Math.cos(l * 22) * 0.06 : 0;
      p.y = -air * 8 + 2 * dip;
      p.sy = 1 - 0.06 * dip + 0.04 * air - sq; p.sx = 1 / Math.sqrt(p.sy);
      p.lL2 = 22 * dip + 18 * air; p.lR2 = 22 * dip + 13 * air;
      p.aL1 = 8 + 12 * air; p.aR1 = 8 + 7 * air;
      p.head = 3 * dip - 2 * air;
    },
  }));

  // ------------------------------------------------------------ peek over the screen's edge
  // He walks right up to the end of his screen (never past it: he stays 10 px clear) and leans out
  // over the edge, shading his eyes, as if looking down off a cliff at what's beyond the bezel.
  b.register("peek", (): Action => {
    let side = 1, baseX = 0, edgeX = 0;
    return {
      name: "peek", dur: 7, fps: "mid", priority: 1,
      enter(b) {
        const m = b.world.monitorAt(b.world.fx).work;
        side = b.world.fx > m.x + m.w / 2 ? 1 : -1;
        baseX = b.world.fx;
        const [lo, hi] = b.world.range();
        edgeX = side > 0 ? hi : lo;
      },
      update(b, t, _dt, p) {
        const w = b.world;
        const go = easeInOut(seg(t, 0, 1.4)) * (1 - easeInOut(seg(t, 5.6, 7)));
        w.fx = baseX + (edgeX - baseX) * go;
        const out = t > 1.4 && t < 5.6 ? easeInOut(seg(t, 1.4, 1.9)) * (1 - easeInOut(seg(t, 5.1, 5.6))) : 0;
        b.facing = t < 5.6 ? side : -side;
        gait(p, t * 8 * (go > 0.02 && go < 0.98 ? 1 : 0), 0.6);
        // lean out from the hips over the edge, one hand shading the eyes
        p.rot = side * 9 * out;
        p.torso = side * 8 * out;
        p.lookX = side * 0.7 * out; p.pupilX = side * 0.8 * out; p.lookY = 0.25 * out;
        if (out > 0) {
          p.aR1 = 8 + 128 * out; p.aR2 = 6 + 50 * out;
          p.aL1 = 8 - 30 * out; p.aL2 = 6 + 20 * out;
          p.lL1 = -14 * out; p.lR1 = 6 * out;
        }
        if (out > 0.5) { p.eyeMode = t % 2.2 < 0.35 ? "squint" : "normal"; p.mouth = t > 3.6 ? "smile" : "o"; }
      },
      exit(b) {
        const [lo, hi] = b.world.range();
        b.world.fx = clamp(b.world.fx, lo, hi);
      },
    };
  });
}

// keep type import alive for consumers
export type { Pose };
