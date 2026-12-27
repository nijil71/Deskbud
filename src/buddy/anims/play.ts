// Interactive reactions: touching him, playing with the cursor, typing along, things you drop on him.
import type { Buddy, Action } from "../buddy";
import { arc, bump, clamp, easeInOut, easeOut, easeOutBack, env, once, pick, rand, seg, snapIn, type Pose } from "../pose";
import { armsCrossed, armsUp, crouch, handToMouth, holdBeside, holdFront, hop, sit, sweatDrop, toBrow, tuck, typing } from "./util";
import { moveTo } from "./flight";
import { CX, GROUND } from "../rig";

const NS = "http://www.w3.org/2000/svg";
const every = (t: number, dt: number, period: number) => Math.floor(t / period) !== Math.floor((t - dt) / period);

/** Laptop typing driven by your real keystrokes (falls back to a gentle idle rhythm). */
export function typeTaps(p: Pose, b: Buddy, t: number) {
  if (b.typedWithin(1.5)) {
    p.aL1 = -14; p.aR1 = -14;
    p.aL2 = -30 - b.tapL * 12; p.aR2 = -30 - b.tapR * 12;
    p.head = 4 + (b.tapL - b.tapR) * 1.5;
    p.lookY = 0.55; p.pupilY = 0.9;
  } else typing(p, t, 0.35);
}

export function registerPlay(b: Buddy) {
  // ------------------------------------------------------------ touch: hair → boing
  b.register("boing", (): Action => ({
    name: "boing", dur: 1.3, fps: "high", priority: 4,
    enter(b) { b.rig.impulse("hair", 1.2); const h = b.headPos(); for (const s of [-1, 1]) b.fx.emit("spark2", h.x + s * 88, h.y - 74, { vx: s * 30, vy: -30, life: 0.5, s: 0.9 }); },
    update(_b, t, _dt, p) {
      const k = bump(seg(t, 0, 0.5));
      p.sy = 1 - k * 0.07; p.sx = 1 + k * 0.05;
      p.eyeMode = t < 0.45 ? "squint" : "happy"; p.mouth = t < 0.45 ? "o" : "smile";
      p.pupilY = -0.9; p.lookY = -0.4 * (1 - seg(t, 0.8, 1.3));
      // pats his hair back down
      const pat = env(t, 0.36, 0.52, 1.0, 1.28), tap = env(t, 0.6, 0.66, 0.68, 0.78) + env(t, 0.82, 0.88, 0.9, 1.0);
      if (pat > 0) { toBrow(p, "R", pat, -14 - 14 * tap); p.head = 3 * tap; p.headY = 1.5 * tap; }
    },
  }));

  // ------------------------------------------------------------ touch: glasses → push them back up
  b.register("fixGlasses", (): Action => ({
    name: "fixGlasses", dur: 1.6, fps: "high", priority: 4,
    enter(b) { b.rig.impulse("glasses", 1); },
    update(_b, t, _dt, p) {
      const slip = 1 - easeInOut(seg(t, 0.55, 0.9));
      p.glassesY = 7 * easeOut(seg(t, 0, 0.12)) * slip;
      p.eyeMode = t < 0.5 ? "squint" : "normal";
      p.lidTilt = -0.45 * bump(seg(t, 0, 1.6)); // a mildly unimpressed look
      p.mouth = "flat";
      const k = bump(seg(t, 0.3, 1.25));
      handToMouth(p, "R", k);
      p.aR1 -= 14 * k; p.aR2 += 10 * k; // a little higher: finger to the bridge
      p.head = -3 * k; p.pupilX = 0; p.pupilY = 0;
    },
  }));

  // ------------------------------------------------------------ touch: nose → boop
  b.register("boop", (): Action => ({
    name: "boop", dur: 1.1, fps: "high", priority: 4,
    enter(b) { b.rig.impulse("head", 1); const h = b.headPos(); b.fx.emit("heart", h.x + b.facing * 82, h.y - 6, { vy: -46, life: 1, s: 0.9, s1: 1.5, wob: 14 }); },
    update(_b, t, _dt, p) {
      const k = bump(seg(t, 0, 0.35));
      p.head = -6 * k; p.headY = 3 * k; p.sy = 1 - 0.05 * k;
      p.eyeMode = t < 0.35 ? "squint" : "happy"; p.mouth = t < 0.35 ? "o" : "smile"; p.blush = 0.6 * bump(seg(t, 0, 1.1));
      p.pupilX = 0; p.pupilY = 0.2;
    },
  }));

  // ------------------------------------------------------------ touch: belly → tickle
  b.register("tickle", (): Action => ({
    name: "tickle", dur: 1.9, fps: "high", priority: 4,
    enter(b) { b.rig.impulse("head", 0.6); },
    update(b, t, dt, p) {
      const k = 1 - seg(t, 1.4, 1.9);
      p.eyeMode = "happy"; p.mouth = "grin"; p.blush = 0.7 * k;
      p.rot = Math.sin(t * 26) * 3.5 * k; p.torso = -8 * k; p.sy = 1 - 0.05 * k;
      p.head = Math.sin(t * 13) * 6 * k; p.headY = 2 * k;
      holdFront(p, 0.8 * k); p.aL2 -= 14 * k; p.aR2 -= 14 * k; // hugging his tummy
      p.lL2 = Math.max(0, Math.sin(t * 14)) * 16 * k;
      if (every(t, dt, 0.35) && t < 1.3) b.fx.emit("note", CX + (Math.random() < 0.5 ? -92 : 92), 200, { vy: -50, life: 0.9, wob: 18, s: 1 });
    },
  }));

  // ------------------------------------------------------------ touch: feet → hop
  // Crouch (fast down, cushioned), off the floor on a gravity arc with the arms leading up and then
  // trailing as he drops, a squash on landing that recoils once and settles.
  b.register("hop", (): Action => ({
    name: "hop", dur: 0.9, fps: "high", priority: 4,
    update(b, t, dt, p) {
      const T0 = 0.15, AIR = 0.4;
      const down = env(t, 0, T0 - 0.02, T0 - 0.02, T0 + 0.04);
      const u = (t - T0) / AIR, air = u > 0 && u < 1 ? arc(u) : 0;
      const land = t - T0 - AIR, sq = land > 0 ? Math.exp(-land * 13) * Math.cos(land * 20) * 0.13 : 0, sqk = Math.max(0, sq) / 0.13;
      p.y = -air * 36;
      p.sy = 1 - 0.09 * down + (u > 0 && u < 1 ? 0.09 * Math.abs(1 - 2 * u) : 0) - sq; p.sx = 1 / Math.sqrt(p.sy);
      if (air > 0) tuck(p, air); else crouch(p, 11 * down + 9 * sqk);
      // arms: swing back in the crouch, lead up on take-off, float higher as he comes down
      const lead = u > 0 ? (u < 1 ? 0.45 + 0.3 * seg(u, 0.45, 1) : 0.75 * (1 - seg(land, 0, 0.3))) : 0;
      armsUp(p, lead, 30);
      p.aL1 -= 26 * down; p.aR1 -= 22 * down;
      p.head = 4 * down - 3 * air + 3 * sqk;
      p.eyeMode = down > 0.5 || (land > 0 && land < 0.08) ? "squint" : air > 0.15 ? "wide" : "normal";
      p.mouth = air > 0.15 ? "open" : "o";
      if (once(land, dt, 0)) b.fx.burst("dust", CX, GROUND - 4, 3, 30);
    },
  }));

  // ------------------------------------------------------------ poked too much → grumpy
  b.register("grumpy", (a?: { text?: string }): Action => ({
    name: "grumpy", dur: 2.6, fps: "mid", priority: 4, noLook: true,
    enter(b) { if (a?.text) b.say?.(a.text, { ms: 2400 }); b.facing = -b.facing; },
    update(b, t, dt, p) {
      const k = easeOutBack(seg(t, 0, 0.35));
      armsCrossed(p);
      p.eyeMode = "normal"; p.eyes = 0.55; p.lidTilt = -0.8 * k; p.mouth = "frown";
      p.head = -8 * k; p.lookX = -0.5 * k; p.pupilX = 0.9; p.torso = -3;
      p.lR1 = Math.max(0, Math.sin(t * 9)) * 10 * seg(t, 0.5, 0.9) * (1 - seg(t, 1.6, 2)); // foot tap
      if (every(t, dt, 0.7) && t < 2) { const h = b.headPos(); for (const s of [-1, 1]) b.fx.emit("steam", h.x + s * 98, h.y - 16, { vx: s * 34, vy: -34, life: 0.8, s: 1.1, s1: 1.7 }); }
    },
  }));

  // ------------------------------------------------------------ cursor resting above his head → reach & jump for it
  b.register("reachUp", (a: { at: () => { x: number; y: number } | null; caught?: () => void }): Action => {
    let jumped = false, got = false;
    return {
      name: "reachUp", dur: 3.4, fps: "high", priority: 2, noLook: true,
      update(b, t, dt, p) {
        const c = a.at();
        const h = b.headPos();
        if (c) { b.lookAt = c; b.facing = c.x >= CX + p.x ? 1 : -1; }
        p.pupilY = -1; p.lookY = -0.55; p.pupilX = c ? clamp((c.x - h.x) / 60, -1, 1) : 0;
        if (t < 1.5) { // tiptoe stretch, one arm up, wiggling fingers
          const k = easeOut(seg(t, 0, 0.4));
          p.y = -5 * k; p.sy = 1 + 0.04 * k; p.lL2 = 0; p.lR2 = 0;
          p.aR1 = 8 + 112 * k; p.aR2 = 6 + (26 + Math.sin(t * 16) * 9) * k;
          p.eyeMode = "normal"; p.mouth = "o";
          return;
        }
        // the jump: the hand reaches ~70px higher at the top
        const j = seg(t, 1.5, 2.35);
        const air = arc(j), off = env(t, 1.5, 1.53, 1.55, 1.66), hit = env(t, 2.34, 2.36, 2.46, 2.65);
        p.y = -air * 46; p.sy = 1 + (j > 0 && j < 1 ? 0.07 * Math.abs(1 - 2 * j) : 0) - 0.08 * off - 0.08 * hit; p.sx = 1 / Math.sqrt(p.sy);
        armsUp(p, 1, 20); p.aL1 = 8 + (p.aL1 - 8) * easeInOut(seg(t, 1.5, 1.68)); if (air > 0) tuck(p, air * 0.8); if (hit > 0) crouch(p, 10 * hit);
        p.mouth = "open"; p.eyeMode = "wide";
        if (!jumped && j > 0.45) {
          jumped = true;
          // still hovering over his head at the top of the jump → tagged it
          got = !!c && Math.abs(c.x - h.x) < 110 && h.y - c.y > 60 && h.y - c.y < 240;
          if (got) { b.fx.burst("star", c!.x, c!.y, 4, 70); a.caught?.(); }
        }
        if (t > 2.35) {
          b.lookAt = null;
          p.y = 0; armsUp(p, 1 - seg(t, 2.35, 2.8));
          p.eyeMode = got ? "happy" : "normal"; p.mouth = got ? "grin" : "flat";
          if (!got) { p.lidTilt = -0.4; p.head = -6; }
        }
      },
      exit(b) { b.lookAt = null; },
    };
  });

  // ------------------------------------------------------------ "laser pointer": pounce on the cursor
  b.register("pounce", (a: { x: number }): Action => {
    let sx = 0, dx = 0;
    return {
      name: "pounce", dur: 0.95, fps: "high", priority: 2, noLook: true,
      enter(b) {
        const [lo, hi] = b.world.range();
        sx = b.world.fx;
        const tx = clamp(a.x, lo, hi);
        dx = clamp(tx - sx, -90 * b.world.scale, 90 * b.world.scale);
        if (Math.abs(dx) > 2) b.facing = Math.sign(dx);
      },
      update(b, t, _dt, p) {
        const down = seg(t, 0, 0.28), j = seg(t, 0.28, 0.7), land = seg(t, 0.7, 0.95);
        if (down < 1) { // wiggle the bum, eyes locked on
          const k = easeOut(down);
          // (lean kept small: his big head would poke out of the window)
          p.sy = 1 - 0.1 * k; p.sx = 1 + 0.06 * k; p.torso = 6 * k; p.rot = Math.sin(t * 40) * 2 * k; p.headY = 4 * k;
          crouch(p, 14 * k); p.aL1 = -20; p.aR1 = -20;
          p.eyeMode = "normal"; p.eyes = 0.8; p.mouth = "flat"; p.pupilX = 1; p.pupilY = 0.6;
          return;
        }
        moveTo(b, sx + dx * j, b.world.fy);
        const air = arc(j);
        p.y = -air * 40; p.torso = 7; p.rot = 4 * air;
        p.aL1 = 62 + 20 * air; p.aR1 = 76 + 20 * air; p.aL2 = -26; p.aR2 = -10; // paws out front
        p.lL1 = -52 * air; p.lR1 = -30 * air; p.lL2 = 14; p.lR2 = 26; // legs trailing behind
        p.eyeMode = "wide"; p.mouth = "open";
        if (land > 0) {
          const k = env(land, -0.01, 0.02, 0.4, 1);
          p.y = 0; crouch(p, 14 * k); p.sy = 1 - 0.1 * k; p.sx = 1 + 0.1 * k; p.torso = 7 * k; p.aL1 = -40 * k; p.aR1 = -40 * k;
          p.eyeMode = "squint"; p.mouth = "smile";
        }
      },
    };
  });

  b.register("pant", (): Action => ({
    name: "pant", dur: 2.4, fps: "mid", priority: 2,
    update(b, t, dt, p) {
      p.mouth = "tongue"; p.eyeMode = "happy";
      const puff = env(t % 0.5, 0, 0.1, 0.14, 0.44); // in quick, out slow, the shoulders heaving
      p.sy = 0.985 + 0.045 * puff; p.sx = 1 / Math.sqrt(p.sy); p.torso = 8 - 2 * puff; p.head = 5 - 5 * puff; p.headY = -2 * puff;
      p.aL1 = -4 + 8 * puff; p.aR1 = -4 + 8 * puff; p.aL2 = -30; p.aR2 = -30; // hands on knees
      crouch(p, 5 - 2 * puff);
      if (t > 0.4 && t < 1.8 && every(t, dt, 0.5)) sweatDrop(b);
    },
  }));

  // ------------------------------------------------------------ high five (touch his raised hand with the cursor)
  b.register("highFive", (a: { text?: string; touched: () => boolean; onSlap?: () => void }): Action => {
    let slapT = -1;
    return {
      name: "highFive", dur: 7, fps: "high", priority: 2,
      enter(b) { if (a.text) b.say?.(a.text, { ms: 3000 }); },
      update(b, t, dt, p) {
        if (slapT < 0 && t > 0.3 && a.touched()) {
          slapT = t; b.rig.impulse("hair", 0.6);
          const h = b.handPos("R");
          b.fx.burst("star", h.x, h.y, 6, 110);
          a.onSlap?.();
        }
        if (slapT >= 0) { // celebrate: a hop and a grin
          const u = t - slapT;
          const smack = env(u, 0, 0.04, 0.08, 0.2); // the hand gives, then up he goes
          hop(p, u, 0.2, 0.4, 28); armsUp(p, 1 - easeInOut(seg(u, 0.75, 1.1)), 10); p.aL1 = 8 + (p.aL1 - 8) * seg(u, 0.12, 0.26); p.aR2 += 26 * smack; p.head = -5 * smack;
          p.eyeMode = "happy"; p.mouth = "grin"; p.blush = 0.4;
          if (u > 1.4) return true;
          return;
        }
        const k = easeOutBack(seg(t, 0, 0.35));
        // palm up, waiting; every so often he bobs it at you ("come on!") with a little rise on his toes
        const come = t > 1.2 ? env((t - 1.2) % 1.7, 0, 0.1, 0.14, 0.3) + env((t - 1.2) % 1.7, 0.3, 0.4, 0.44, 0.66) : 0, hung = easeInOut(seg(t, 5.5, 6.2));
        p.aR1 = 8 + 110 * k * (1 - hung); p.aR2 = 6 + (32 + 16 * come) * k * (1 - hung);
        p.y = -4 * come * (1 - hung); p.sy = 1 + 0.02 * come * (1 - hung);
        p.eyeMode = "normal"; p.mouth = t > 5 ? "flat" : "smile"; p.head = 6 * k;
        if (t > 5.5) { p.lidTilt = 0.4 * hung; p.head = 6 + 5 * hung; p.torso = 3 * hung; p.pupilY = 0.6 * env(t, 5.9, 6.1, 6.6, 6.8); p.mouth = "flat"; } // …left hanging
        void dt;
      },
    };
  });

  // ------------------------------------------------------------ typing along with you
  b.register("typeAlong", (): Action => ({
    name: "typeAlong", dur: Infinity, fps: "mid", priority: 1, noLook: true, scene: "laptop", blend: 0.4,
    update(b, t, dt, p) {
      sit(p, t, 0.08);
      typeTaps(p, b, t);
      p.mouth = t % 9 < 0.8 ? "tongue" : "flat";
      if (t % 11 > 10) { p.lookY = 0; p.pupilY = 0; p.pupilX = 0.6; p.head = 0; } // glance over at you
      if (b.typedWithin(60) && !b.typedWithin(3.5)) return true; // you stopped → so does he
      if (b.flow && every(t, dt, 4.5)) b.fx.emit("spark2", CX + (Math.random() < 0.5 ? -92 : 92), 210, { vy: -30, life: 1.2, s: 0.7, wob: 12 });
    },
  }));

  // ------------------------------------------------------------ something's being dragged over him
  b.register("eager", (): Action => ({
    name: "eager", dur: 8, fps: "mid", priority: 3,
    update(_b, t, _dt, p) {
      const k = easeOutBack(seg(t, 0, 0.3));
      // arms out wide, grabbing at the air ("gimme, gimme"), a double bounce, then a beat of wiggly holding still
      const c = t % 1.3, grab = env(c, 0, 0.08, 0.12, 0.24) + env(c, 0.26, 0.34, 0.38, 0.52), grabL = env(c, 0.07, 0.15, 0.19, 0.31) + env(c, 0.33, 0.41, 0.45, 0.59);
      hop(p, c, 0.02, 0.2, 7 * k); hop(p, c, 0.4, 0.22, 11 * k);
      p.aR1 = 8 + 66 * k; p.aL1 = 8 + 62 * k; p.aR2 = 6 + (12 + 46 * grab) * k; p.aL2 = 6 + (14 + 46 * grabL) * k;
      p.eyeMode = "wide"; p.mouth = c < 0.7 ? "open" : "o"; p.head = (Math.floor(t / 1.3) % 2 ? 5 : -4) * k;
    },
  }));

  // ------------------------------------------------------------ caught what you dropped: hold it up
  b.register("holdUp", (a: { prop: string; dur?: number; text?: string; html?: boolean; read?: boolean }): Action => ({
    name: "holdUp", dur: a.dur ?? 3, fps: "mid", priority: 3,
    enter(b) { b.rig.impulse("head", 0.8); },
    update(_b, t, _dt, p) {
      const k = easeOutBack(seg(t, 0, 0.4));
      p.y = -arc(seg(t, 0.02, 0.3)) * 10;
      if (a.read) { // reading it: eyes scan the lines
        holdFront(p, k); p.propR = a.prop;
        p.pupilX = Math.sin(t * 5) * 0.7; p.pupilY = 0.5 + (Math.floor(t * 0.8) % 3) * 0.15; p.lookY = 0.3;
        p.eyeMode = "normal"; p.mouth = "o";
      } else {
        p.propR = a.prop; holdBeside(p, "R", k);
        const look = env(t, 0.9, 1.0, 1.7, 1.85); p.pupilX = 0.8 * look; // a proud glance at it
        p.eyeMode = t < 0.5 ? "wide" : "happy"; p.mouth = "smile"; p.head = 6;
      }
    },
  }));

  // ------------------------------------------------------------ a photo you dropped, held up like a sign
  b.register("showPhoto", (a: { src: string; dur?: number }): Action => {
    let g: SVGGElement | null = null;
    return {
      name: "showPhoto", dur: a.dur ?? 5, fps: "mid", priority: 3,
      enter(b) {
        g = document.createElementNS(NS, "g") as SVGGElement;
        g.innerHTML = `<rect x="-52" y="-46" width="104" height="92" rx="4" fill="var(--paper)" stroke="var(--ink)" stroke-width="3"/>
          <image href="${a.src}" x="-46" y="-40" width="92" height="70" preserveAspectRatio="xMidYMid slice"/>
          <rect x="-46" y="-40" width="92" height="70" fill="none" stroke="var(--ink)" stroke-width="1.5"/>`;
        b.rig.fx.appendChild(g);
      },
      update(b, t, _dt, p) {
        const k = easeOutBack(seg(t, 0, 0.45)) * (1 - easeInOut(seg(t, (a.dur ?? 5) - 0.4, a.dur ?? 5)));
        // held out in front of him by both edges, his face beaming over the top of it (over his head it was
        // out of his reach and just floated there); tilted one way, then the other, so you get a good look
        p.aL1 = 8 + 60 * k; p.aR1 = 8 + 60 * k; p.aL2 = 6 + 8 * k; p.aR2 = 6 + 8 * k;
        p.y = -7 * arc(seg(t, 0.1, 0.34));
        const c = Math.max(0, t - 1.1) % 2.6, tilt = t > 1.1 ? -env(c, 0, 0.2, 0.9, 1.15) + env(c, 1.3, 1.5, 2.2, 2.45) : 0;
        p.eyeMode = t < 0.5 ? "wide" : "happy"; p.mouth = "grin"; p.blush = 0.3;
        p.head = -3 * tilt; p.rot = 2 * tilt; p.lookY = 0.1;
        const L = b.handPos("L"), R = b.handPos("R"), x = (L.x + R.x) / 2, y = (L.y + R.y) / 2 + 12;
        g?.setAttribute("transform", `translate(${x.toFixed(1)},${y.toFixed(1)}) rotate(${(4 * tilt).toFixed(2)}) scale(${(0.15 + 0.65 * k).toFixed(3)})`);
      },
      exit() { g?.remove(); },
    };
  });

  void pick;
}
