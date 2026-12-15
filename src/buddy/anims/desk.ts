// Acting out what happens on your desktop (src-tauri/src/desk.rs and the shelf's watcher):
// you copy files → he reaches up and snatches them out of the air; a download lands → it drops
// into his arms; a USB stick goes in → he holds it up, and waves it off when it's pulled;
// the internet drops → he's left holding a cut cable; the Recycle Bin is emptied → he sweeps up.
import type { Buddy, Action } from "../buddy";
import { bump, clamp, easeIn, easeInOut, easeOut, easeOutBack, env, rand, seg, snapIn } from "../pose";
import { holdFront } from "./util";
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
        const up = reach * (1 - pull);
        p.aR1 = 8 + (150 - 8) * up; p.aR2 = 6 + (14 - 6) * up;
        p.aL1 = 8 + 24 * up; p.aL2 = 6;
        if (t > 0.4) p.propR = prop;
        if (t > 0.4 && !popped) {
          popped = true;
          b.fx.emit("spark2", CX + 40, GROUND - 230, { vy: -20, life: 0.4, s: 0.9 });
          b.rig.impulse("hair", 0.6);
        }
        if (pull > 0) {
          // both hands round it in front of his chest
          holdFront(p, Math.min(1, pull + hug * 0.2));
          p.aR1 += 4 * (1 - pull);
        }
        p.eyeMode = t < 0.42 ? "wide" : t > 1.1 ? "happy" : "normal";
        p.mouth = t < 0.42 ? "o" : "smile";
        // a satisfied little squeeze and nod
        const nod = env(t, 1.2, 1.32, 1.36, 1.55);
        p.head = 6 * nod; p.sx = 1 + 0.03 * nod;
        if (a?.cut) {
          // cut: a sideways glance, "moving this somewhere, are we?"
          const g = env(t, 1.6, 1.75, 2.3, 2.5);
          p.pupilX = side * 0.9 * g; p.lidTilt = -0.4 * g; p.lookX += side * 0.3 * g;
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
          if (t < 0.55) el.setAttribute("transform", `translate(${(CX + fallX * (1 - k)).toFixed(1)},${(-20 + (GROUND - 150 + 20) * k).toFixed(1)}) rotate(${((1 - k) * 40).toFixed(0)})`);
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
        const lt = t - 0.55, give = Math.exp(-lt * 7) * Math.sin(lt * 14 + 1.2);
        p.y = 7 * Math.max(0, give); p.sy = 1 - 0.06 * Math.max(0, give);
        p.lL2 = 20 * Math.max(0, give); p.lR2 = 20 * Math.max(0, give);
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
      p.y = -10 * bump(seg(t, 0.45, 0.75));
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
      p.aR1 = 8 + 108 * up; p.aR2 = 6 + (30 + Math.sin(t * 14) * 24) * up;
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
      p.propR = "plug"; p.aR1 = 8 + 84 * k; p.aR2 = 6 + 96 * k;
      p.lookX = 0.35 * k; p.pupilX = 0.7 * k; p.pupilY = 0.1;
      const shake = env(t, 1.4, 1.5, 2.2, 2.3);
      p.aR2 += Math.sin(t * 40) * 10 * shake;
      if (shake > 0.5 && every(t, dt, 0.25)) b.fx.emit("spark", CX + 60, GROUND - 110, { vx: rand(-30, 30), vy: -40, life: 0.4, s: 0.6 });
      const shrug = env(t, 3.2, 3.5, 4.4, 4.8);
      p.aL1 = 8 + 40 * shrug; p.aL2 = 6 - 70 * shrug; p.headY = -3 * shrug; p.head = -6 * shrug;
      p.mouth = t > 3.2 ? "wavy" : "o"; p.eyeMode = "normal"; p.lidTilt = 0.4;
      if (every(t, dt, 1.8)) b.fx.emit("sweat", CX + 50, 150, { vy: 20, g: 200, life: 0.7, s: 0.8 });
    },
  }));

  // ------------------------------------------------------------ the Recycle Bin was emptied: he sweeps up
  b.register("sweep", (a?: { text?: string }): Action => ({
    name: "sweep", dur: 4.2, fps: "mid", priority: 2,
    enter(b) { if (a?.text) b.say?.(a.text, { ms: 3000 }); },
    update(b, t, dt, p) {
      const k = easeOut(seg(t, 0, 0.3)) * (1 - easeInOut(seg(t, 3.6, 4.2)));
      // both hands on the broom, brushing side to side; the body follows the strokes
      const s = Math.sin(t * 7);
      p.propR = k > 0.3 ? "broom" : "";
      p.aR1 = 8 + (-20 + s * 18 - 8) * k; p.aR2 = 6 + (-16 - 6) * k;
      p.aL1 = 8 + (-34 + s * 14 - 8) * k; p.aL2 = 6 + (-40 - 6) * k;
      p.torso = 10 * k + s * 3 * k; p.rot = s * 2 * k; p.head = 6 * k;
      p.lookY = 0.5 * k; p.pupilY = 0.8 * k;
      p.mouth = t % 2 < 1 ? "smile" : "o";
      if (k > 0.5 && every(t, dt, 0.18)) b.fx.emit("dust", CX + 40 * b.facing + s * 20, GROUND - 6, { vx: s * 60, vy: -rand(10, 30), life: 0.6, s: 0.6, s1: 1.4 });
      if (t > 3.6 && t - dt <= 3.6) b.fx.burst("spark2", CX + 40 * b.facing, GROUND - 10, 4, 50);
    },
  }));

  // keep clamp imported for future tuning without lint noise
  void clamp;
}
