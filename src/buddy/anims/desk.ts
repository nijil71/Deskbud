// Acting out what happens on your desktop (src-tauri/src/desk.rs and the shelf's watcher):
// you copy files → he reaches up and snatches them out of the air; a download lands → it drops
// into his arms; a USB stick goes in → he holds it up, and waves it off when it's pulled;
// the internet drops → he's left holding a cut cable; the Recycle Bin is emptied → he sweeps up.
import type { Buddy, Action } from "../buddy";
import { arc, easeIn, easeInOut, easeOut, easeOutBack, env, once, rand, seg, snapIn } from "../pose";
import { crouch, holdBeside, holdFront, sweatDrop } from "./util";
import { CX, GROUND } from "../rig";

const NS = "http://www.w3.org/2000/svg";
const every = (t: number, dt: number, period: number) => Math.floor(t / period) !== Math.floor((t - dt) / period);

/** Which way the pointer is from him (where you just copied from, most likely). */
const cursorSide = (b: Buddy) => (b.cursorLocal.x < CX - 20 ? -1 : b.cursorLocal.x > CX + 20 ? 1 : b.facing);

export function registerDesk(b: Buddy) {
  // ------------------------------------------------------------ you copied files: he grabs them
  // Anticipation (eyes up, a dip), a reach up toward where you were, the thing pops into his
  // hand, he snatches it down to his chest and hugs it; cut = a quick double-take first.
  b.register("grab", (a?: { prop?: string; cut?: boolean; text?: string; dur?: number }): Action => {
    const prop = a?.prop ?? "paper";
    const T = a?.dur ?? 3.2;
    let side = 1, popped = false;
    return {
      name: "grab", dur: T, fps: "high", priority: 2, blend: 0.15,
      enter(b) { side = cursorSide(b); b.facing = side; if (a?.text) b.say?.(a.text, { ms: 2600 }); },
      update(b, t, _dt, p) {
        const dip = env(t, 0, 0.12, 0.14, 0.26);              // anticipation
        const reach = snapIn(seg(t, 0.18, 0.42));               // up and out
        const pull = easeInOut(seg(t, 0.62, 0.95));             // snatch it down
        const hug = easeOutBack(seg(t, 0.85, 1.15));
        p.y = 4 * dip - 8 * reach * (1 - pull);
        p.sy = 1 - 0.05 * dip + 0.04 * reach * (1 - pull);
        p.lookY = -0.6 * reach * (1 - pull) + 0.25 * hug; p.pupilY = -0.9 * reach * (1 - pull) + 0.5 * hug;
        p.lookX = 0.4 * reach * (1 - pull);
        // the reaching arm: up high (150°), then down to the chest
        const up = reach;
        p.aR1 = 8 + (150 - 8) * up; p.aR2 = 6 + (14 - 6) * up;
        p.aL1 = 8 + 24 * up; p.aL2 = 6;
        if (t > 0.4) p.propR = prop;
        if (t > 0.4 && !popped) {
          popped = true;
          const h = b.handPos("R"); b.fx.emit("spark2", h.x + side * 16, h.y - 26, { vy: -20, life: 0.4, s: 1.1 });
          b.rig.impulse("hair", 0.6);
        }
        if (pull > 0) {
          // both hands round it in front of his chest
          // (from where the arms are: holdFront alone starts from his sides)
          const { aL1, aL2, aR1, aR2 } = p, w = Math.min(1, pull + hug * 0.2);
          holdFront(p);
          p.aL1 = aL1 + (p.aL1 - aL1) * w; p.aL2 = aL2 + (p.aL2 - aL2) * w; p.aR1 = aR1 + (p.aR1 - aR1) * w; p.aR2 = aR2 + (p.aR2 - aR2) * w;
        }
        p.eyeMode = t < 0.42 ? "wide" : t > 1.1 ? "happy" : "normal";
        p.mouth = t < 0.42 ? "o" : "smile";
        // a satisfied little squeeze and nod
        const nod = env(t, 1.2, 1.32, 1.36, 1.55);
        p.head = 6 * nod; p.sx = 1 + 0.03 * nod;
        if (a?.cut) {
          // cut: a sideways glance, "moving this somewhere, are we?"
          const g = env(t, 1.6, 1.75, 2.3, 2.5);
          p.pupilX = 0.9 * g; p.lidTilt = -0.4 * g; p.lookX += 0.3 * g;
        }
        // put it down to his side at the end
        const away = easeInOut(seg(t, T - 0.45, T));
        if (away > 0) { p.aL1 = 8 + (p.aL1 - 8) * (1 - away); p.aL2 = 6 + (p.aL2 - 6) * (1 - away); p.aR1 = 8 + (p.aR1 - 8) * (1 - away); p.aR2 = 6 + (p.aR2 - 6) * (1 - away); if (away > 0.6) p.propR = ""; }
      },
    };
  });

  // ------------------------------------------------------------ a download / screenshot drops in from above
  b.register("catchDrop", (a?: { prop?: string; text?: string; dur?: number }): Action => {
    const prop = a?.prop ?? "box";
    let el: SVGGElement | null = null, caught = false;
    const fallX = rand(-14, 14);
    return {
      name: "catchDrop", dur: a?.dur ?? 3.2, fps: "high", priority: 2, blend: 0.12,
      enter(b) {
        el = document.createElementNS(NS, "g") as SVGGElement;
        el.innerHTML = `<g transform="scale(1.1)">${{
          box: `<path d="M-16 -12 h32 v26 h-32z" fill="#d9a066" stroke="var(--ink)" stroke-width="2.6"/><path d="M-16 -4 h32 M-4 -12 v8 h8 v-8" stroke="var(--ink)" stroke-width="1.6" fill="none"/>`,
          pic: `<rect x="-18" y="-14" width="36" height="28" rx="2" fill="var(--paper)" stroke="var(--ink)" stroke-width="2.6"/><path d="M-13 9 l9 -10 l6 6 l5 -5 l7 9z" fill="#46a758"/><circle cx="9" cy="-6" r="3.5" fill="#f4c542"/>`,
          paper: `<path d="M-12 -16 h20 l6 6 v24 h-26z" fill="var(--paper)" stroke="var(--ink)" stroke-width="2.6"/><path d="M-7 -6 h14 M-7 0 h14 M-7 6 h9" stroke="var(--ink)" stroke-width="1.4"/>`,
        }[prop] ?? ""}</g>`;
        b.rig.fx.appendChild(el);
        if (a?.text) setTimeout(() => b.actionName === "catchDrop" && b.say?.(a.text!, { ms: 2800 }), 650);
      },
      update(b, t, _dt, p) {
        // it falls (accelerating) from above his head into his hands at 0.55 s
        const k = easeIn(seg(t, 0.05, 0.55));
        if (el) {
          if (t < 0.55) el.setAttribute("transform", `translate(${(CX + fallX * (1 - k)).toFixed(1)},${(-20 + (GROUND - 69 + 20) * k).toFixed(1)}) rotate(${((1 - k) * 40).toFixed(0)})`);
          else el.style.display = "none";
        }
        // ready: arms out, eyes up, following it down
        const ready = easeOut(seg(t, 0, 0.25));
        p.lookY = -0.7 * ready * (1 - k) + 0.3 * k; p.pupilY = -1 * (1 - k) + 0.4 * k;
        if (t < 0.55) {
          p.aL1 = 8 + 50 * ready; p.aR1 = 8 + 50 * ready; p.aL2 = 6 - 50 * ready; p.aR2 = 6 - 50 * ready;
          p.eyeMode = "wide"; p.mouth = "o";
          return;
        }
        if (!caught) { caught = true; b.fx.burst("dust", CX, GROUND - 4, 4, 50); }
        // the catch: knees give, the weight pulls him down, then he stands up with it
        const lt = t - 0.55;
        const down = env(lt, -0.01, 0.03, 0.14, 0.4);
        crouch(p, 12 * down); p.sy = 1 - 0.06 * down + 0.02 * env(lt, 0.34, 0.44, 0.46, 0.66); p.headY = 3 * down;
        holdFront(p, 1); p.propR = prop;
        p.eyeMode = lt > 0.5 ? "happy" : "normal"; p.mouth = "smile";
        p.head = 4 * env(lt, 0.6, 0.75, 0.8, 1.0);
      },
      exit() { el?.remove(); },
    };
  });

  // ------------------------------------------------------------ a USB stick goes in / comes out
  b.register("driveIn", (a?: { text?: string }): Action => ({
    name: "driveIn", dur: 3, fps: "mid", priority: 2,
    enter(b) { b.rig.impulse("hair", 0.8); if (a?.text) b.say?.(a.text, { ms: 2600 }); },
    update(_b, t, _dt, p) {
      // pulls it from behind his back, holds it up proudly, a little hop
      const k = easeOutBack(seg(t, 0.15, 0.5));
      p.propR = t > 0.3 ? "usb" : "";
      p.aR1 = 8 + (-30 - 8) * (1 - k) * seg(t, 0, 0.15) + (120 - 8) * k; p.aR2 = 6 + 20 * k;
      p.y = -11 * arc(seg(t, 0.45, 0.75));
      p.pupilX = 0.7 * env(t, 0.7, 0.8, 1.3, 1.45); // a look at it, then back at you
      p.head = -4 * k + 6 * env(t, 1.5, 1.62, 1.66, 1.9); // and a proud nod
      p.eyeMode = t > 0.5 ? "happy" : "wide"; p.mouth = "grin";
      p.lookY = -0.3 * k; p.pupilY = -0.6 * k;
    },
  }));
  b.register("driveOut", (a?: { text?: string }): Action => ({
    name: "driveOut", dur: 2.6, fps: "mid", priority: 2,
    enter(b) { if (a?.text) b.say?.(a.text, { ms: 2400 }); },
    update(_b, t, _dt, p) {
      // waves it goodbye, then tucks it away
      const up = easeOutBack(seg(t, 0, 0.3)) * (1 - easeInOut(seg(t, 1.9, 2.4)));
      p.propR = t < 2.1 ? "usb" : "";
      p.aR1 = 8 + 108 * up; p.aR2 = 6 + (38 + Math.sin(t * 14) * 22) * up;
      p.mouth = "smile"; p.eyeMode = t > 1.6 ? "closed" : "normal"; p.head = -3 * up;
    },
  }));

  // ------------------------------------------------------------ the internet dropped: he's holding the cut cable
  b.register("netDown", (a?: { text?: string }): Action => ({
    name: "netDown", dur: 6, fps: "mid", priority: 2,
    enter(b) { if (a?.text) b.say?.(a.text, { ms: 4000 }); },
    update(b, t, dt, p) {
      // looks at the cable end, gives it a shake, a shrug
      const k = easeOut(seg(t, 0, 0.4));
      // holds the cut end up in front of his face and stares at it
      p.propR = "plug"; holdBeside(p, "R", k);
      p.lookX = 0.35 * k; p.pupilX = 0.8 * k; p.pupilY = -0.35; p.head = 5 * k;
      const shake = env(t, 1.4, 1.5, 2.2, 2.3);
      p.aR2 += Math.sin(t * 40) * 12 * shake;
      if (shake > 0.5 && every(t, dt, 0.2)) { const h = b.handPos("R"); b.fx.emit("spark2", h.x, h.y - 24, { vx: rand(-30, 30), vy: -40, life: 0.4, s: 0.8 }); }
      const shrug = env(t, 3.2, 3.5, 4.4, 4.8);
      p.aL1 = 8 + 50 * shrug; p.aL2 = 6 + 44 * shrug; p.headY = -3 * shrug; p.head = 5 * k - 13 * shrug; p.sy = 1 + 0.02 * shrug;
      p.pupilX *= 1 - shrug; p.lookX *= 1 - shrug; p.pupilY *= 1 - shrug; // turns to you: "…now what?"
      p.mouth = t > 3.2 ? "wavy" : "o"; p.eyeMode = "normal"; p.lidTilt = 0.4;
      if (every(t, dt, 1.8)) sweatDrop(b);
    },
  }));

  // ------------------------------------------------------------ the Recycle Bin was emptied: he sweeps up
  b.register("sweep", (a?: { text?: string }): Action => ({
    name: "sweep", dur: 4.2, fps: "mid", priority: 2,
    enter(b) { if (a?.text) b.say?.(a.text, { ms: 3000 }); },
    update(b, t, dt, p) {
      const k = easeOut(seg(t, 0, 0.3)) * (1 - easeInOut(seg(t, 3.6, 4.2)));
      // both hands on the broom, brushing side to side; the body follows the strokes
      // a stroke: out fast (that's the one that moves the dust), held, and drawn back slower
      const c = (t % 0.72) / 0.72, s = c < 0.5 ? -1 + 2 * snapIn(seg(c, 0, 0.38)) : 1 - 2 * easeInOut(seg(c, 0.5, 1));
      p.propR = k > 0.3 ? "broom" : "";
      p.aR1 = 8 + (31 + s * 7 - 8) * k; p.aR2 = 6 + (14 + s * 4 - 6) * k;
      p.aL1 = 8 + (-76 + s * 8 - 8) * k; p.aL2 = 6 + (-22 - 6) * k;
      p.torso = (6 + s * 4) * k; p.rot = s * 1.5 * b.facing * k; p.head = (5 - s * 3) * k; p.pupilX = 0.7 * k; p.lookX = 0.3 * k;
      p.lookY = 0.5 * k; p.pupilY = 0.8 * k;
      p.mouth = t % 2 < 1 ? "smile" : "o";
      if (k > 0.5 && every(t, dt, 0.12)) { const h = b.handPos("R", 42); if (c < 0.45) for (let i = 0; i < 2; i++) b.fx.emit("dust", h.x + rand(-6, 10) * b.facing, GROUND - 5, { vx: b.facing * rand(40, 110), vy: -rand(10, 40), g: 60, life: 0.6, s: 0.6, s1: 1.4 }); }
      if (once(t, dt, 3.6)) b.fx.burst("spark2", CX + 70 * b.facing, GROUND - 12, 4, 60);
    },
  }));
}
