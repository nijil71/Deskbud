// Useful stuff: keep-alive nudge, focus, reminders, system reactions, utilities.
import { invoke } from "@tauri-apps/api/core";
import type { Buddy, Action } from "../buddy";
import { arc, clamp, easeInOut, easeOutBack, env, leave, once, rand, seg, snapIn } from "../pose";
import { armsUp, crouch, eyesUp, gaitPlanted, handToMouth, holdBeside, holdFront, hop, picket, sit, sweatDrop, thumbsUp, toBrow } from "./util";
import { CX, GROUND } from "../rig";
import { moveTo } from "./flight";
import { typeTaps } from "./play";
import { still } from "../../shared/stillness";

const every = (t: number, dt: number, period: number, offset = 0) =>
  Math.floor((t - offset) / period) !== Math.floor((t - offset - dt) / period) && t > offset;

export function registerWork(b: Buddy) {
  // ------------------------------------------------------------ Teams keep-alive nudge
  // Walk/run towards the cursor, push it (real 1px move + F15), dust off hands.
  b.register("nudge", (): Action => {
    let phase = 0, stage: "notice" | "go" | "push" | "dust" = "notice", st = 0, pushed = false;
    return {
      name: "nudge", dur: 14, fps: "high", priority: 6, noLook: false,
      update(b, t, dt, p) {
        const w = b.world;
        st += dt;
        const cur = b.cursorLocal;
        if (stage === "notice") {
          p.eyeMode = "wide"; p.mouth = "o"; p.y = -arc(st / 0.3) * 9;
          if (once(st, dt, 1e-6)) { const m = b.markPos(); b.fx.emit("bang", m.x, m.y, { vy: -20, life: 0.8 }); }
          if (st > 0.6) { stage = "go"; st = 0; }
          return;
        }
        if (stage === "go") {
          // walk under the cursor (screen x), but never more than ~3.5s
          const o = w.windowOrigin();
          const targetX = o.x + cur.x * w.scale - 60 * w.scale * Math.sign(cur.x - CX || 1);
          const [lo, hi] = w.range();
          const tx = clamp(targetX, lo, hi);
          const d = tx - w.fx;
          if (Math.abs(d) < 6 * w.scale || st > 3.5) { stage = "push"; st = 0; b.facing = Math.sign(cur.x - CX) || b.facing; return; }
          b.facing = Math.sign(d);
          const run = Math.abs(d) > 260 * w.scale;
          const step = Math.min(Math.abs(d), (run ? 210 : 90) * w.scale * dt);
          moveTo(b, w.fx + Math.sign(d) * step, w.fy);
          phase += (step / w.scale / (run ? 26 : 18)) * Math.PI;
          gaitPlanted(p, phase, run ? 26 : 18, run);
          p.mouth = "open"; p.eyeMode = "normal";
          return;
        }
        if (stage === "push") {
          const k = st / 1.3;
          const wind = easeInOut(seg(k, 0, 0.35));
          const shove = easeOutBack(seg(k, 0.35, 0.55));
          const back = easeInOut(seg(k, 0.7, 1));
          const ext = (wind * 0.4 + shove * 0.6) * (1 - back);
          // both arms thrust towards the facing side
          p.aR1 = 8 + 66 * ext - 34 * wind * (1 - shove); p.aR2 = 6 + 2 * ext + 50 * wind * (1 - shove); // (higher and the hand lands on his own face)
          p.aL1 = 8 - 80 * ext; p.aL2 = 6 - 8 * ext;
          p.torso = -6 * wind + 14 * shove * (1 - back);
          p.lL1 = -24 * shove * (1 - back); p.lR1 = 26 * shove * (1 - back); p.lR2 = 10 * shove;
          p.eyeMode = shove > 0.3 && back < 0.5 ? "squint" : "normal";
          p.mouth = shove > 0.3 && back < 0.5 ? "grin" : "flat";
          if (!pushed && k > 0.45) {
            pushed = true;
            invoke("do_nudge").catch(() => {});
            const h = b.handPos("R", 8); b.fx.burst("spark2", h.x, h.y, 4, 90);
          }
          if (k >= 1) { stage = "dust"; st = 0; }
          return;
        }
        // dust off hands, thumbs-up
        const k = st / 1.6;
        const clap = Math.abs(Math.sin(st * 18)) * (1 - seg(k, 0.5, 0.6));
        p.aL1 = -40 + clap * 10; p.aR1 = -40 + clap * 10; p.aL2 = -50; p.aR2 = -50;
        if (k > 0.6) { p.aL1 = 8; p.aL2 = 6; thumbsUp(p); }
        p.eyeMode = "happy"; p.mouth = "smile";
        if (st < dt * 1.5) { b.fx.burst("dust", CX, GROUND - 60, 4, 40); }
        if (k >= 1) return true;
      },
      exit() { if (!pushed) invoke("do_nudge").catch(() => {}); },
    };
  });

  // ------------------------------------------------------------ focus session (typing on laptop)
  b.register("focus", (a?: { dur?: number }): Action => ({
    name: "focus", dur: a?.dur ?? Infinity, fps: "idle", priority: 2, noLook: true, scene: "laptop", blend: 0.45,
    update(b, t, dt, p) {
      sit(p, t, 0.1);
      p.hat = "headphones";
      typeTaps(p, b, t); // in time with your real keystrokes
      p.mouth = t % 12 < 1 ? "tongue" : "flat";
      if (t % 14 > 12.6) { p.aR1 = -140; p.aR2 = 40; p.pupilY = 0; p.lookY = 0; } // sip/think pause
      if (every(t, dt, 3.2)) { const h = b.headPos(); b.fx.emit("note", h.x + (Math.random() < 0.5 ? -94 : 94), h.y - 20, { vy: -30, life: 1.6, wob: 25, s: 1.1 }); }
    },
  }));

  b.register("breakTime", (a?: { text?: string }): Action => ({
    name: "breakTime", dur: 5, fps: "high", priority: 3,
    enter(b) { if (a?.text) b.say?.(a.text); },
    update(_b, t, _dt, p) {
      // follow along: up, over to one side and hold, over to the other and hold, tall on tiptoe, and down.
      // The hips lead each lean, the chest and the head come after.
      const dip = env(t, 0, 0.16, 0.18, 0.4);
      const up = env(t, 0.2, 0.6, 4.25, 4.7), upL = env(t, 0.28, 0.7, 4.32, 4.75);
      const side = (lag: number) => -env(t, 0.9 + lag, 1.3 + lag, 1.95, 2.25 + lag) + env(t, 2.15 + lag, 2.6 + lag, 3.2, 3.5 + lag);
      const tall = env(t, 3.5, 3.75, 4.05, 4.3);
      armsUp(p, up, 10);
      p.aL1 = 8 + 105 * upL; p.aL2 = 6 + 37 * upL;
      p.aL1 -= 20 * dip; p.aR1 -= 20 * dip;
      if (dip > 0) crouch(p, 6 * dip);
      p.rot = 9 * side(0); p.torso = 8 * side(0.06); p.head = 6 * side(0.14) - 5 * tall;
      p.y = -5 * tall; p.sy = 1 - 0.03 * dip + 0.035 * up + 0.03 * tall; p.sx = 1 / Math.sqrt(p.sy);
      p.eyeMode = "happy"; p.mouth = "smile";
    },
  }));

  // ------------------------------------------------------------ wellbeing reminders
  b.register("drink", (a?: { text?: string }): Action => ({
    name: "drink", dur: 5, fps: "mid", priority: 3,
    enter(b) { if (a?.text) b.say?.(a.text); },
    update(b, t, dt, p) {
      p.propR = "bottle";
      // key poses: the bottle snaps up to the mouth and holds; the head tips back a beat after the hand;
      // two swallows you can see; then the bottle comes down and an "ahh". The free hand goes to his
      // hip a beat behind the drinking hand.
      const reach = env(t, 0.5, 0.82, 3.0, 3.45), tip = env(t, 0.6, 0.95, 2.95, 3.4);
      const gulp = env(t, 1.45, 1.53, 1.58, 1.75) + env(t, 2.2, 2.28, 2.33, 2.5);
      const ahh = env(t, 3.4, 3.55, 3.95, 4.5);
      handToMouth(p, "R", reach);
      p.head = -16 * tip + 3 * ahh; p.lookY = -0.45 * tip; p.headY = 1.6 * gulp;
      p.sy = 1 + 0.03 * ahh - 0.012 * gulp; p.sx = 1 / Math.sqrt(p.sy);
      p.mouth = reach > 0.6 ? "sip" : ahh > 0.25 ? "open" : "smile";
      p.eyeMode = tip > 0.5 ? "closed" : "happy";
      const kL = env(t, 0.58, 0.9, 3.08, 3.55);
      p.aL1 = 8 + 30 * kL; p.aL2 = 6 - 50 * kL;
      if (tip > 0.8 && every(t, dt, 0.4)) { const h = b.handPos("R"); b.fx.emit("drop", h.x + rand(-6, 6), h.y - 8, { vx: rand(-40, 40), vy: -50, g: 300, life: 0.6, s: 1.5 }); }
      if (once(t, dt, 3.5)) for (const s of [-1, 1]) b.fx.emit("spark2", CX + s * 94, 200, { vx: s * 14, vy: -20, life: 0.6, s: 0.8 });
    },
  }));

  b.register("eyeBreak", (a?: { secs?: number }): Action => {
    const secs = a?.secs ?? 20;
    return {
      name: "eyeBreak", dur: secs + 2, fps: "idle", priority: 3, noLook: true,

      update(b, t, dt, p) {
        // both hands bring the binoculars up over his glasses; then he scans in looks that stop and hold
        // (something over there… and there), leaning in a little when he finds something
        const k = env(t, 0.1, 0.55, secs + 1.2, secs + 1.7), k2 = env(t, 0.18, 0.62, secs + 1.25, secs + 1.8);
        const on = k > 0.6;
        p.propR = on ? "" : "binoculars"; if (on) p.hat = "binoculars";
        eyesUp(p, k, k2);
        const spots = [-0.8, 0.5, -0.2, 0.9], n = Math.floor(t / 2.6), u = snapIn(seg(t % 2.6, 0, 0.6));
        const at = spots[(n + 3) % 4] + (spots[n % 4] - spots[(n + 3) % 4]) * u, found = env(t % 2.6, 1.2, 1.4, 2.0, 2.3);
        p.lookX = at * 0.6 * k; p.head = at * 6 * k; p.torso = (at * 3 + 3 * found) * k; p.lookY = -0.15 * k;
        p.mouth = found > 0.4 && on ? "smile" : "o";
        // the seconds left run down on a small ring beside him, not in words
        b.count?.(on && t < secs ? 1 - t / secs : null, secs);
        if (once(t, dt, secs + 1.4)) for (const s of [-1, 1]) b.fx.emit("spark2", CX + s * 94, 200, { vx: s * 14, vy: -20, life: 0.6, s: 0.8 });
      },
      exit(b) { b.count?.(null, secs); },
    };
  });

  b.register("posture", (): Action => ({
    name: "posture", dur: 4, fps: "mid", priority: 3,

    update(_b, t, _dt, p) {
      // slouch (sinks in and holds), sit up tall with a stretch that recoils, then a thumbs-up a beat later
      const slouch = env(t, 0, 0.35, 0.8, 1.05);
      const tall = env(t, 0.85, 1.1, 3.4, 3.9), pop = env(t, 0.85, 1.0, 1.0, 1.25);
      const thumb = env(t, 1.15, 1.35, 3.3, 3.75);
      p.torso = 7 * slouch; p.head = 9 * slouch - 2 * pop; p.hipY = 3 * slouch;
      p.sy = 1 - 0.06 * slouch + 0.03 * tall + 0.02 * pop; p.sx = 1 / Math.sqrt(p.sy);
      p.eyeMode = slouch > 0.5 ? "sad" : "happy"; p.mouth = slouch > 0.5 ? "frown" : "smile";
      thumbsUp(p, thumb);
    },
  }));

  // ------------------------------------------------------------ receipts, and the slip he holds out to you
  /** "Got it, done": a nod and a thumbs-up, instead of a bubble that says "Copied!" */
  b.register("gotIt", (): Action => ({
    name: "gotIt", dur: 1.25, fps: "mid", priority: 2, blend: 0.12,
    update(_b, t, _dt, p) {
      // the thumb snaps up and holds; the nod comes a beat after it, once
      const thumb = env(t, 0.02, 0.16, 0.92, 1.2), nod = env(t, 0.2, 0.3, 0.36, 0.56);
      thumbsUp(p, thumb);
      p.head = 7 * nod; p.headY = 2 * nod; p.sy = 1 + 0.02 * thumb - 0.02 * nod; p.sx = 1 / Math.sqrt(p.sy);
      p.eyeMode = "happy"; p.mouth = "smile";
    },
  }));

  /** A slip of paper turned up beside his head: he puts his hand to it, looks at it, then at you. */
  b.register("present", (a?: { side?: () => number }): Action => ({
    name: "present", dur: 1.9, fps: "mid", priority: 2, blend: 0.12, noLook: true,
    update(b, t, _dt, p) {
      const at = a?.side?.() ?? 1, side = (at || 1) * Math.sign(b.facing || 1);
      const k = env(t, 0.02, 0.24, 1.45, 1.85), look = env(t, 0.0, 0.1, 0.72, 0.84);
      holdBeside(p, side > 0 ? "R" : "L", k);
      p.lookX = 0.5 * side * look; p.pupilX = 0.9 * side * look; p.pupilY = -0.2 * look;
      p.head = 4 * side * k - 3 * side * env(t, 0.78, 0.9, 1.4, 1.7); // then a small tilt: "see?"
      p.sy = 1 + 0.02 * env(t, 0.02, 0.2, 0.3, 0.5); p.sx = 1 / Math.sqrt(p.sy);
      p.eyeMode = "normal"; p.mouth = t > 0.8 ? "smile" : "o";
    },
  }));

  b.register("holdSign", (a: { text: string; dur?: number }): Action => ({
    name: "holdSign", dur: a.dur ?? 6, fps: "mid", priority: 4,
    enter(b) { b.rig.setSceneText(a.text); },
    update(b, t, _dt, p) {
      b.rig.setSceneText(a.text);
      const k = picket(p, t, a.dur ?? 6);
      // eyes on you first, then the face reacts beside the sign (Wile E. Coyote's rule)
      p.mouth = t < 0.3 ? "o" : "open"; p.eyeMode = t > 0.3 && t < 0.42 ? "wide" : "normal";
      p.lookY = -0.1 * k;
    },
  }));

  b.register("holdNote", (a: { text: string }): Action => ({
    name: "holdNote", dur: 6, fps: "mid", priority: 3,
    enter(b) { b.say?.(`📝 ${a.text}`, { ms: 6000 }); },
    update(_b, t, _dt, p) {
      p.propR = "paper";
      const k = easeOutBack(seg(t, 0, 0.5));
      holdBeside(p, "R", k);
      p.mouth = "smile"; p.head = 6 * k; p.pupilX = 0.6 * env(t, 0.5, 0.6, 1.3, 1.5);
    },
  }));

  // ------------------------------------------------------------ system awareness
  b.register("sweaty", (a?: { cpu?: number }): Action => ({
    name: "sweaty", dur: 6, fps: "mid", priority: 2,
    enter(b) { b.say?.(`Phew, CPU at ${Math.round(a?.cpu ?? 90)}%… 🥵`, { ms: 3200 }); },
    update(b, t, dt, p) {
      p.propR = "fan";
      p.aR1 = 70 + Math.sin(t * 16) * 10; p.aR2 = 80;
      // tongue-out panting: quick in, slower out; now and then he screws his eyes shut
      const pant = env(t % 0.55, 0, 0.12, 0.16, 0.5), phew = t % 2.4 > 1.7;
      p.mouth = "open"; p.eyeMode = phew ? "squint" : "normal"; p.eyes = 0.6; p.lidTilt = 0.5;
      p.head = -4 + 3 * pant; p.torso = 3; p.sy = 1 + 0.03 * pant; p.sx = 1 / Math.sqrt(p.sy);
      p.aL1 = 14; p.aL2 = -4;
      if (every(t, dt, 0.4)) sweatDrop(b);
    },
  }));

  b.register("heavyBox", (a?: { mem?: number; text?: string; label?: string }): Action => ({
    name: "heavyBox", dur: 6, fps: "mid", priority: 2, scene: "box",
    enter(b) { if (a?.text !== "") b.say?.(a?.text ?? `Memory at ${a?.mem ?? 90}%! This is heavy 📦`, { ms: 3200 }); },
    update(b, t, dt, p) {
      // the box's label: RAM, or the full drive's letter; never mirrored when he faces left
      const lab = b.rig.svg.querySelector<SVGTextElement>(".box-label");
      if (lab) { const want = a?.label ?? "RAM"; if (lab.textContent !== want) lab.textContent = want; lab.setAttribute("transform", `scale(${b.facing < 0 ? -1 : 1},1)`); }
      p.aL1 = 46; p.aR1 = 46; p.aL2 = -10; p.aR2 = -10;
      p.sy = 0.95 + Math.sin(t * 10) * 0.015; p.rot = Math.sin(t * 3) * 3;
      p.lL1 = 8; p.lR1 = -8; p.lL2 = 18 + Math.sin(t * 10) * 4; p.lR2 = 18 - Math.sin(t * 10) * 4;
      p.mouth = "wavy"; p.eyeMode = "squint";
      if (every(t, dt, 0.8)) sweatDrop(b);
    },
  }));

  b.register("lowBattery", (a?: { pct?: number }): Action => ({
    name: "lowBattery", dur: 6, fps: "mid", priority: 3,
    enter(b) { b.say?.(`Battery ${a?.pct ?? 15}%… plug me in? 🔌`, { ms: 4000 }); },
    update(_b, t, _dt, p) {
      // running down: he droops, nods off, jerks awake, droops again… then holds up the plug, hopefully
      const k = easeInOut(seg(t, 0, 0.8)), plug = env(t, 2.7, 3.0, 5.5, 5.9), ask = env(t, 3.9, 4.1, 4.7, 5.0);
      const nod = (easeInOut(seg(t, 0.7, 1.35)) * (1 - snapIn(seg(t, 1.42, 1.5))) + easeInOut(seg(t, 1.7, 2.4)) * (1 - snapIn(seg(t, 2.5, 2.6)))) * (1 - plug);
      const jerk = env(t, 1.42, 1.5, 1.52, 1.7) + env(t, 2.5, 2.58, 2.6, 2.8);
      p.torso = 5 * k + 4 * nod; p.head = 7 * k + 13 * nod - 5 * jerk - 9 * ask; p.headY = 4 * nod;
      p.sy = 1 - 0.05 * k - 0.03 * nod + 0.03 * jerk;
      crouch(p, 3 * k + 2 * nod);
      p.aL1 = 2; p.aR1 = 2; p.aL2 = 0; p.aR2 = 0;
      p.eyes = clamp(0.5 - 0.42 * nod + 0.4 * jerk + 0.25 * plug, 0.05, 1); p.lidTilt = 0.4; p.mouth = nod > 0.6 ? "o" : "frown"; p.glassesY = 4 * k;
      if (plug > 0) { holdBeside(p, "R", plug); if (plug > 0.3) p.propR = "plug"; p.pupilX = 0.7 * plug * (1 - ask); }
    },
  }));

  b.register("charging", (): Action => ({
    name: "charging", dur: 2.6, fps: "high", priority: 3,

    update(b, t, dt, p) {
      // a jolt runs up him (stiff, hair on end), two hops that aren't twins, then he flexes, full of beans
      if (once(t, dt, 0.06)) { b.rig.impulse("hair", 1.4); for (const s of [-1, 1]) b.fx.burst("spark2", CX + s * 92, 230, 4, 130); }
      const jolt = env(t, 0, 0.06, 0.2, 0.32);
      hop(p, t, 0.42, 0.34, 20); hop(p, t, 0.95, 0.42, 32);
      p.sy *= 1 + 0.06 * jolt; p.sx = 1 / Math.sqrt(p.sy);
      const up = env(t, 0.4, 0.56, 1.42, 1.62), flex = env(t, 1.5, 1.7, 2.25, 2.55), flexL = env(t, 1.58, 1.78, 2.25, 2.55);
      armsUp(p, up, 20);
      p.aR1 += (84 - p.aR1) * flex; p.aR2 += (62 - p.aR2) * flex; p.aL1 += (80 - p.aL1) * flexL; p.aL2 += (66 - p.aL2) * flexL;
      p.aL1 += 26 * jolt; p.aR1 += 26 * jolt;
      p.head = -4 * flex; p.torso = -2 * flex;
      p.eyeMode = t < 0.3 ? "wide" : "happy"; p.mouth = t < 0.3 ? "o" : "grin";
    },
  }));

  // ------------------------------------------------------------ utilities
  b.register("camera", (a?: { then?: () => void; /** seconds in: it's up already */ at?: number }): Action => {
    let snapped = false;
    return {
      name: "camera", dur: 2.4, fps: "high", priority: 4,
      update(b, t0, _dt, p) {
        const t = t0 + (a?.at ?? 0);
        // up to his eyes with both hands, a crouch to line it up, click (a kick back), and a pleased look over it
        const k = env(t, 0, 0.36, 1.6, 2.0), k2 = env(t, 0.08, 0.44, 1.62, 2.08), on = k > 0.6;
        p.propR = on ? "" : "camera"; if (on) p.hat = "camera";
        eyesUp(p, k, k2);
        const aim = env(t, 0.5, 0.75, 1.08, 1.12), kick = env(t, 1.1, 1.14, 1.2, 1.45);
        if (aim > 0) crouch(p, 5 * aim);
        p.torso = 5 * aim - 5 * kick; p.head = 4 * aim - 6 * kick;
        p.eyeMode = t > 1.5 ? "happy" : "normal"; p.mouth = t > 1.2 ? "grin" : "flat";
        if (!snapped && t > 1.1) {
          snapped = true;
          const h = b.headPos(); b.fx.burst("spark2", h.x + b.facing * 34, h.y - 14, 7, 160);
          const flash = still() ? null : document.getElementById("flash");
          flash?.classList.remove("go"); void flash?.getBoundingClientRect(); flash?.classList.add("go");
          setTimeout(() => a?.then?.(), 250);
        }
      },
    };
  });

  b.register("catchPaper", (a?: { text?: string }): Action => {
    let paper: SVGGElement | null = null;
    const from = Math.random() < 0.5 ? -1 : 1;
    return {
      name: "catchPaper", dur: 2.4, fps: "high", priority: 2,
      enter(b) {
        paper = document.createElementNS("http://www.w3.org/2000/svg", "g") as SVGGElement;
        paper.innerHTML = `<path d="M-9 -7 h14 l4 4 v10 h-18z" fill="var(--paper)" stroke="var(--ink)" stroke-width="2"/><path d="M-5 -2 h10 M-5 2 h8" stroke="var(--ink)" stroke-width="1.2"/>`;
        b.rig.fx.appendChild(paper);
        b.facing = from;
      },
      update(b, t, dt, p) {
        const k = seg(t, 0, 0.7);
        const hx = CX + p.x + from * 99, hy = GROUND + p.y - 158; // where his hand is waiting, beside his hair
        const x = hx + from * (1 - k) * 150, y = hy - Math.sin(k * Math.PI) * 50 - (1 - k) * 20;
        if (paper) {
          if (t < 0.7) paper.setAttribute("transform", `translate(${x.toFixed(1)},${y.toFixed(1)}) rotate(${(1 - k) * 360 * from})`);
          else paper.style.display = "none";
        }
        p.eyeMode = t < 0.7 ? "wide" : "happy";
        p.pupilX = 1 - 0.4 * seg(t, 0.7, 0.9); p.lookX = 0.4; // (he faces the way it comes from)
        // the arm goes out to meet it; it arrives with a snap that rocks him back, then he gives it a shake
        const reach = env(t, 0.2, 0.55, 2.0, 2.35), hit = env(t, 0.69, 0.73, 0.76, 1.0);
        holdBeside(p, "R", reach);
        p.aR2 += -16 * hit + (t > 1.1 && t < 1.6 ? Math.sin(t * 24) * 7 : 0);
        p.rot = -from * 4 * hit; p.head = 5 * hit; p.sy = 1 - 0.03 * hit;
        if (t >= 0.7 && reach > 0.4) p.propR = "paper";
        p.mouth = t > 0.7 ? "smile" : "o";
        if (once(t, dt, 0.7) && a?.text) b.say?.(`📋 ${a.text}`, { ms: 1800 });
      },
      exit() { paper?.remove(); },
    };
  });

  b.register("weather", (a: { kind: "rain" | "snow" | "sun" | "cloud" | "storm"; text: string }): Action => ({
    name: "weather", dur: 6, fps: "mid", priority: 2,
    enter(b) { b.say?.(a.text, { ms: 5000 }); },
    update(b, t, dt, p) {
      if (a.kind === "rain" || a.kind === "storm") {
        p.propR = "umbrella"; p.aR1 = 34; p.aR2 = -30; p.mouth = "flat"; p.lookY = -0.3; p.pupilY = -0.7;
        // it pours down past the umbrella on both sides, and patters off the top of it
        for (let i = 0; i < 2; i++) if (every(t, dt, 0.09, i * 0.04)) {
          const s = Math.random() < 0.5 ? -1 : 1;
          b.fx.emit("drop", CX + s * rand(96, 134), 60 + rand(-40, 40), { vy: 430, life: 0.6, s: 2 });
        }
        if (every(t, dt, 0.16)) b.fx.emit("drop", CX + rand(-60, 60), 74, { vx: rand(-50, 50), vy: -50, g: 420, life: 0.28, s: 1.3 });
        p.head = -3; p.pupilX = t % 3 < 1.5 ? 0.5 : -0.5;
      } else if (a.kind === "snow") {
        p.mouth = "o"; p.eyeMode = "happy"; p.rot = t % 2.2 < 0.9 ? Math.sin(t * 40) * 1.4 : 0; holdFront(p, 0.85); // shivers in bouts, arms wrapped round him
        if (every(t, dt, 0.18)) b.fx.emit("flake", CX + rand(-120, 120), 40, { vy: 66, life: 4.6, wob: 30, vr: 90, s: 1.2 });
      } else if (a.kind === "sun") {
        p.hat = "sunglasses"; thumbsUp(p, env(t, 0.4, 0.62, 5.3, 5.8)); p.mouth = "grin"; p.head = 6 * env(t, 0.3, 0.6, 5.3, 5.8);
      } else { // clouds: eyes up, a hand to his brow, following one across the sky
        const k = env(t, 0.4, 0.75, 5.0, 5.6), drift = -0.7 + 1.4 * easeInOut(seg(t, 1, 4.6));
        p.pupilY = -0.9; p.lookY = -0.4; p.pupilX = drift * k; p.lookX = drift * 0.5 * k; p.head = (drift * 5 - 4) * k; p.mouth = "o";
        toBrow(p, "R", k);
      }
    },
  }));

  b.register("magic", (): Action => ({
    name: "magic", dur: 2.6, fps: "high", priority: 2,
    update(b, t, dt, p) {
      p.propR = "wand";
      // two swishes and a flourish: cock back, whip across, hold (sparkles come off the wand's own star)
      const wh = env(t, 0.25, 0.4, 0.55, 0.75) + env(t, 0.85, 1.0, 1.15, 1.35), end = env(t, 1.45, 1.65, 2.2, 2.55);
      p.aR1 = 48 + 30 * wh + 62 * end; p.aR2 = 40 - 26 * wh - 4 * end;
      p.aL1 = 8 + 40 * end; p.aL2 = 6 - 30 * end; p.torso = 5 * wh - 3 * end; p.head = 4 * wh - 5 * end;
      p.eyeMode = "happy"; p.mouth = "grin";
      const tip = b.handPos("R", 32);
      if (every(t, dt, end > 0.5 ? 0.06 : 0.12)) b.fx.emit("star", tip.x + rand(-6, 6), tip.y + rand(-6, 6), { vx: rand(-50, 50), vy: rand(-60, 0), life: 0.8, vr: 300, s: 0.6 });
    },
  }));

  b.register("holdPhone", (a?: { text?: string }): Action => ({
    name: "holdPhone", dur: 4, fps: "mid", priority: 2,
    enter(b) { if (a?.text) b.say?.(a.text, { ms: 3800 }); },
    update(_b, t, _dt, p) {
      holdFront(p); p.aL1 = 8; p.aL2 = 6;
      p.propR = "phone"; p.pupilY = 0.8; p.lookY = 0.4; p.head = 6;
      p.mouth = t % 2 < 1 ? "o" : "smile";
    },
  }));
}
