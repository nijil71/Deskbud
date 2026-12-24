// Personality: hobbies, emotions, sleep.
import type { Buddy, Action } from "../buddy";
import { arc, bump, clamp, easeInOut, easeOutBack, env, leave, once, pick, rand, seg, snapIn } from "../pose";
import { armsUp, handToMouth, holdBeside, holdFront, sit, sitAt, tuck } from "./util";
import { CX, GROUND } from "../rig";

const NS = "http://www.w3.org/2000/svg";
const every = (t: number, dt: number, period: number, offset = 0) =>
  Math.floor((t - offset) / period) !== Math.floor((t - offset - dt) / period) && t > offset;

export function registerLife(b: Buddy) {
  // ------------------------------------------------------------ sleep (until woken)
  b.register("sleep", (a?: { sitting?: boolean; cap?: boolean; dur?: number }): Action => ({
    name: "sleep", dur: a?.dur ?? Infinity, fps: "low", priority: 1, blend: 1.2, noLook: true, noBlink: true,
    update(b, t, dt, p) {
      const sitting = a?.sitting ?? true;
      if (sitting) sit(p, t, 0.15);
      const br = Math.sin(t * 1.3);
      p.head = 16 + br * 2; p.headY = 4 + br; p.torso = 5;
      p.sy *= 1 + br * 0.015;
      p.eyeMode = "closed"; p.mouth = t % 9 < 4.5 ? "o" : "flat";
      p.glassesY = 7;
      p.aL1 = -4; p.aR1 = -4; p.aL2 = -24; p.aR2 = -24;
      p.lookY = 0.4;
      if (a?.cap) p.hat = "nightcap";
      if (every(t, dt, 1.6, 0.8)) {
        const hc = b.headPos();
        b.fx.emit("z", hc.x + 82, hc.y - 74, { vx: 12, vy: -24, life: 2.6, s: 0.7, s1: 1.3, wob: 18 });
      }
    },
  }));

  b.register("wakeUp", (): Action => ({
    name: "wakeUp", dur: 2.4, fps: "high", priority: 2, noLook: true,
    update(b, t, dt, p) {
      if (once(t, dt, 0.24)) b.fx.clear(); // the last z's pop as he wakes
      // starts awake (eyes wide, a "!"), stretches with a yawn, pushes his glasses up, then gets to his feet
      const rise = easeInOut(seg(t, 1.75, 2.15));
      sitAt(p, t, 0, 1 - rise, 1 - snapIn(seg(t, 1.62, 1.85)));
      const jolt = env(t, 0.24, 0.3, 0.42, 0.6), str = env(t, 0.55, 0.75, 1.15, 1.45), push = env(t, 1.3, 1.45, 1.6, 1.8);
      p.head = t < 0.26 ? 16 : 3 * jolt - 8 * str;
      p.headY = 4 * (1 - seg(t, 0.24, 0.3)) - 3 * jolt; p.sy = 1 + 0.05 * jolt + 0.05 * str;
      armsUp(p, str, 20);
      p.aL1 = 8 + (p.aL1 - 8) * seg(t, 0.55, 0.75);
      p.aL1 += 34 * jolt * (1 - str); p.aR1 += 26 * jolt * (1 - str);
      p.eyeMode = t < 0.26 || (str > 0.4 && t > 0.6) ? "closed" : t < 0.6 ? "wide" : "normal";
      p.mouth = str > 0.4 ? "yawn" : t > 1.6 ? "smile" : "o";
      p.glassesY = 7 * (1 - snapIn(seg(t, 1.42, 1.55)));
      if (push > 0 && str < 0.3) handToMouth(p, "R", push); // push glasses up
      if (once(t, dt, 0.27)) { const m = b.markPos(); b.fx.emit("bang", m.x, m.y, { vy: -20, life: 0.8 }); }
    },
  }));

  // ------------------------------------------------------------ yawn & stretch
  b.register("yawn", (): Action => ({
    name: "yawn", dur: 2.6, fps: "mid", priority: 1,
    update(b, t, dt, p) {
      // the breath in (head goes back, the mouth opens), a long held yawn that deepens once, then it
      // shuts, he sags, and wipes away the tear. The free arm stretches up a beat after the hand.
      const k = env(t, 0.15, 0.6, 1.65, 1.95), hand = env(t, 0.3, 0.62, 1.75, 2.2), arm = env(t, 0.45, 0.95, 1.6, 2.1);
      const deep = env(t, 0.95, 1.2, 1.45, 1.7), sag = env(t, 1.85, 2.0, 2.1, 2.5);
      p.mouth = k > 0.35 ? "yawn" : sag > 0.2 ? "flat" : "o"; p.eyeMode = k > 0.45 ? "closed" : "normal";
      p.eyes = 1 - 0.45 * sag;
      p.head = -7 * k - 4 * deep + 5 * sag; p.torso = -2 * k; p.sy = 1 + 0.025 * k + 0.02 * deep - 0.03 * sag;
      handToMouth(p, "R", hand);
      p.aL1 = 8 + 110 * arm; p.aL2 = 6 + 30 * arm + 8 * deep;
      if (once(t, dt, 1.8)) b.fx.emit("sweat", b.headPos().x - 52, b.headPos().y + 14, { vy: 10, g: 120, life: 0.8, s: 0.9 });
    },
  }));

  // A big stretch as a string of key poses, each held long enough to read: a small dip, then the
  // reach (one arm a beat behind the other, head going back last), a trembling hold on tiptoe, lean
  // one way, then the other, and the release, where the arms drop fast and he sags with the exhale.
  b.register("stretch", (): Action => ({
    name: "stretch", dur: 4.7, fps: "high", priority: 1,
    update(_b, t, _dt, p) {
      const dip = env(t, 0, 0.22, 0.26, 0.5);
      const up = env(t, 0.28, 0.9, 3.75, 4.15), up2 = env(t, 0.36, 0.98, 3.8, 4.2);
      const strain = env(t, 0.9, 1.05, 1.6, 1.75);
      const lean = -7 * env(t, 1.7, 2.15, 2.45, 2.75) + 6 * env(t, 2.65, 3.1, 3.4, 3.7);
      const sag = env(t, 4.05, 4.18, 4.25, 4.65);
      armsUp(p, up, 8);
      p.aR1 = 8 + (118 + 1.2 - 8) * up2; // the right arm arrives a beat later
      p.aL1 -= 22 * dip; p.aR1 -= 22 * dip;
      p.sy = 1 - 0.03 * dip + 0.07 * up - 0.04 * sag; p.sx = 1 / Math.sqrt(p.sy);
      p.y = -5 * up * (1 - Math.abs(lean) / 14) + 2 * sag;
      p.lL2 = 6 * dip; p.lR2 = 6 * dip;
      // tiptoe tremble while held at full reach
      const tr = Math.sin(t * 57) * strain;
      p.rot = lean + tr * 0.5; p.torso = lean * 0.4 + tr * 0.4;
      p.aL2 += tr * 3; p.aR2 -= tr * 3;
      p.head = -8 * env(t, 0.45, 1.05, 3.6, 4.1) + lean * 0.2 + 4 * sag;
      const shut = up > 0.55;
      p.eyeMode = shut ? "closed" : "normal";
      p.mouth = t < 0.45 ? "o" : t < 1.8 && shut ? "yawn" : sag > 0.2 ? "o" : shut ? "flat" : "smile";
    },
  }));

  // ------------------------------------------------------------ wave hello
  // Anticipation (the arm swings back and he leans away), the arm snaps up with the forearm dragging
  // behind the elbow and a little lift of the body as it arrives, waves that grow in and taper off,
  // then the arm drops, the forearm following last.
  b.register("wave", (a?: { text?: string }): Action => ({
    name: "wave", dur: 2.35, fps: "high", priority: 2,
    enter(b) { if (a?.text) b.say?.(a.text, { ms: 2600 }); },
    update(_b, t, _dt, p) {
      const ant = env(t, 0, 0.13, 0.13, 0.3);
      const sh = env(t, 0.12, 0.38, 1.78, 2.12), fore = env(t, 0.2, 0.48, 1.9, 2.25);
      const amp = seg(t, 0.42, 0.62) * (1 - 0.45 * seg(t, 1.35, 1.8));
      p.aR1 = 8 - 14 * ant + (116 - 8) * sh;
      p.aR2 = 6 + 4 * ant + (44 - 6) * fore + Math.sin((t - 0.42) * 14.5) * 24 * amp * fore;
      p.rot = -1.5 * ant + 2 * sh; p.torso = -1.5 * sh;
      const lift = env(t, 0.3, 0.42, 0.46, 0.75);
      p.y = -4 * lift; p.sy = 1 - 0.02 * ant + 0.025 * lift; p.sx = 1 / Math.sqrt(p.sy);
      const face = env(t, 0.1, 0.3, 1.9, 2.3);
      p.head = 8 * env(t, 0.18, 0.5, 1.8, 2.25) - 2 * ant;
      p.eyeMode = face > 0.4 ? "happy" : "normal"; p.mouth = face > 0.4 ? "grin" : "o"; p.blush = 0.3 * face;
    },
  }));

  // ------------------------------------------------------------ celebrate
  // Three hops that aren't copies (small, smaller, BIG), each with its crouch and its landing, then
  // a held victory pose before letting go. Hops follow a gravity arc: quick off the floor, hang at
  // the top, quick down.
  const HOPS = [{ at: 0.2, air: 0.42, h: 26, spread: 18 }, { at: 0.8, air: 0.38, h: 18, spread: 40 }, { at: 1.42, air: 0.56, h: 44, spread: 62 }];
  b.register("celebrate", (a?: { text?: string; hat?: boolean }): Action => ({
    name: "celebrate", dur: 3.1, fps: "high", priority: 3,
    enter(b) {
      b.fx.burst("confetti", CX - 80, 170, 11, 220); b.fx.burst("confetti", CX + 80, 170, 11, 220);
      if (a?.text) b.say?.(a.text, { ms: 3000 });
    },
    update(b, t, dt, p) {
      let y = 0, sq = 0, legs = 0, spread = 10, flick = 0;
      for (const h of HOPS) {
        const u = (t - h.at) / h.air;
        sq += 0.1 * env(t, h.at - 0.11, h.at - 0.02, h.at - 0.02, h.at + 0.04); // crouch
        if (u > 0 && u < 1) { y = -arc(u) * h.h; sq -= 0.08 * Math.abs(1 - 2 * u); legs = arc(u); spread = h.spread; flick = arc(u); }
        const land = t - (h.at + h.air);
        if (land > 0 && land < 0.3) sq += Math.exp(-land * 14) * Math.cos(land * 22) * 0.12 * (h.h / 30);
        if (u >= 1) spread = h.spread;
      }
      const arms = env(t, 0.08, 0.3, 2.55, 2.95);
      armsUp(p, arms, spread);
      p.aL2 += 18 * flick; p.aR2 += 26 * flick; // forearms flick up at the top of each hop
      // the victory hold: still, chin up, a little tremble of joy in the hands
      const vic = env(t, 2.05, 2.15, 2.55, 2.8);
      p.aL2 += Math.sin(t * 31) * 4 * vic; p.aR2 += Math.sin(t * 29 + 1) * 4 * vic;
      p.head = -6 * vic + 3 * legs;
      p.y = y;
      p.sy = 1 - sq; p.sx = 1 / Math.sqrt(p.sy);
      tuck(p, legs);
      p.mouth = t < 2.8 ? "grin" : "smile"; p.eyeMode = "happy"; p.blush = 0.5 * env(t, 0, 0.3, 2.6, 3.1);
      if (a?.hat) p.hat = "party";
      if (every(t, dt, 0.7, 0.2) && t < 2.2) { b.fx.burst("star", CX - 88, 190, 1, 130); b.fx.burst("star", CX + 88, 190, 1, 130); }
    },
  }));

  // ------------------------------------------------------------ hobbies
  b.register("read", (): Action => ({
    name: "read", dur: rand(12, 20), fps: "idle", priority: 1, noLook: true, blend: 0.4,
    update(b, t, dt, p) {
      sit(p, t, 0.4);
      holdFront(p);
      p.propR = "book";
      p.lookY = 0.5; p.pupilY = 0.9; p.head = 6;
      p.pupilX = Math.sin(t * 1.6) * 0.7; // eyes scan lines
      const flip = t % 5 > 4.3;
      if (flip) { p.aL1 = -30 + Math.sin(((t % 5) - 4.3) / 0.7 * Math.PI) * 40; }
      p.mouth = t % 8 < 1 ? "smile" : "o";
      if (every(t, dt, 5, 4.6)) b.fx.emit("spark", CX + 46, GROUND - 36, { vy: -24, vx: 14, life: 0.5, s: 0.7 });
    },
  }));

  // Hacker News: opens the paper, reads, then lowers it and peeks at you with the scoop.
  b.register("news", (a?: { dur?: number; sitting?: boolean; onPeek?: () => void }): Action => ({
    name: "news", dur: a?.dur ?? 6.5, fps: "idle", priority: 1, noLook: true, blend: 0.35,
    update(b, t, dt, p) {
      if (a?.sitting) sit(p, t, 0.4);
      const peek = easeInOut(seg(t, 2.0, 2.5)) * (1 - easeInOut(seg(t, 4.6, 5.1))); // lowers the paper to talk
      holdFront(p, 1 - peek * 0.28);
      p.propR = "newspaper";
      p.head = 5 - peek * 7;
      p.lookY = 0.45 * (1 - peek); p.pupilY = 0.85 * (1 - peek);
      p.pupilX = peek > 0.5 ? 0 : Math.sin(t * 2.1) * 0.75;   // eyes scan the columns
      p.eyes = peek > 0.5 ? 1.1 : 1;
      p.mouth = peek > 0.5 ? "open" : "o";
      if (t > 2.0 && t - dt <= 2.0) { for (const s of [-1, 1]) b.fx.emit("spark2", CX + s * 96, GROUND - 170, { vx: s * 20, vy: -24, life: 0.6, s: 0.9 }); a?.onPeek?.(); }
    },
  }));

  b.register("juggle", (): Action => {
    let g: SVGGElement | null = null;
    const balls: SVGElement[] = [];
    return {
      name: "juggle", dur: rand(7, 11), fps: "high", priority: 1, noLook: true,
      enter(b) {
        g = document.createElementNS(NS, "g") as SVGGElement;
        for (let i = 0; i < 3; i++) {
          const c = document.createElementNS(NS, "circle");
          c.setAttribute("r", "6");
          c.setAttribute("fill", ["#e5484d", "#f4c542", "#3e63dd"][i]);
          c.setAttribute("stroke", "var(--ink)");
          c.setAttribute("stroke-width", "2.4");
          g.appendChild(c); balls.push(c as SVGElement);
        }
        b.rig.fx.appendChild(g);
      },
      update(b, t, _dt, p) {
        // A shower: the right hand throws a ball high round his big head, the left catches it and passes it
        // straight back across. Each ball is one third of a cycle behind the last; both hands dip with the
        // catch and flick up with the throw.
        const T = 1.35, ARC = 0.7, HOLD = 0.8, PASS = 0.9;
        const cyc = balls.map((_, i) => (t / T + i / 3) % 1);
        let dipL = 0, dipR = 0;
        for (const c of cyc) { dipL = Math.max(dipL, env(c, ARC - 0.02, ARC + 0.04, ARC + 0.06, HOLD + 0.04)); dipR = Math.max(dipR, env(c, PASS - 0.02, 0.94, 0.95, 1)); }
        p.aL1 = 66 - 20 * dipL; p.aR1 = 66 - 20 * dipR; p.aL2 = 14 + 16 * dipL; p.aR2 = 14 + 16 * dipR;
        p.lL2 = -9 * dipL; p.lL1 = -5 * dipL; p.lR2 = 9 * dipR; p.lR1 = 5 * dipR;
        const L = b.handPos("L"), R = b.handPos("R"), cx = (L.x + R.x) / 2, half = (R.x - L.x) / 2, dir = Math.sign(half) || 1;
        let top = 999, topX = cx;
        balls.forEach((el, i) => {
          const c = cyc[i];
          let x: number, y: number;
          if (c < ARC) {
            const u = c / ARC, wide = Math.min(1, Math.sin(Math.PI * u) * 2.4);
            x = cx + Math.cos(Math.PI * u) * (half + dir * 46 * wide); y = R.y + (L.y - R.y) * u - 8 - 226 * arc(u);
          } else if (c < HOLD) { x = L.x; y = L.y - 7; }
          else if (c < PASS) { const u = (c - HOLD) / (PASS - HOLD); x = L.x + (R.x - L.x) * u; y = L.y - 7 + (R.y - L.y) * u + 6 * arc(u); }
          else { x = R.x; y = R.y - 7; }
          el.setAttribute("cx", x.toFixed(1)); el.setAttribute("cy", y.toFixed(1));
          if (y < top) { top = y; topX = x; }
        });
        // his eyes stay on the highest ball
        const fs = Math.sign(p.face || 1);
        p.pupilY = clamp((top - 180) / 80, -1, 0.4); p.pupilX = clamp((topX - cx) / 70, -1, 1) * fs;
        p.lookY = -0.3; p.lookX = p.pupilX * 0.25; p.head = p.pupilX * 3;
        p.mouth = "tongue"; p.eyeMode = "normal";
        p.y = 1.5 * Math.max(dipL, dipR);
      },
      exit() { g?.remove(); },
    };
  });

  b.register("music", (): Action => ({
    name: "music", dur: rand(10, 16), fps: "mid", priority: 1, noLook: true,
    update(b, t, dt, p) {
      const beat = t * 2.2 * Math.PI;
      p.hat = "headphones";
      p.head = Math.sin(beat) * 7; p.headY = Math.abs(Math.sin(beat)) * 2;
      p.torso = Math.sin(beat) * 3;
      p.rot = Math.sin(beat / 2) * 2;
      p.eyeMode = "closed"; p.mouth = Math.sin(beat / 2) > 0 ? "o" : "smile";
      p.aL1 = 20 + Math.sin(beat) * 12; p.aR1 = 20 - Math.sin(beat) * 12; p.aL2 = 40; p.aR2 = 40;
      p.lR1 = -4; p.lR2 = Math.max(0, Math.sin(beat)) * 22; // foot tap
      if (every(t, dt, 0.9)) {
        const hc = b.headPos();
        b.fx.emit("note", hc.x + pick([-94, 94]), hc.y - 10, { vx: rand(-8, 8), vy: -44, life: 1.8, wob: 26, s: 1.3 });
      }
    },
  }));

  // quiet: writing for you (text actions), as long as it takes: no showing off the drawing, no line,
  // and his idle hobbies don't cut in
  b.register("doodle", (a?: { dur?: number; quiet?: boolean }): Action => ({
    name: "doodle", dur: a?.dur ?? 9, fps: "mid", priority: a?.quiet ? 3 : 1, noLook: true, blend: 0.4,
    enter(b) { if (!a?.quiet) setTimeout(() => b.actionName === "doodle" && b.say?.(pick(["Drew you a cat. 🐱", "Masterpiece. ✏️", "It's abstract.", "Modern art!"]), { ms: 2600 }), 7600); },
    update(_b, t, _dt, p) {
      sit(p, t, 0.3);
      const show = !a?.quiet && t > 7.4;
      p.propL = "paper"; p.propR = "pencil";
      if (!show) {
        p.aL1 = -40; p.aL2 = -66;
        p.aR1 = -30 + Math.sin(t * 13) * 6; p.aR2 = -60 + Math.cos(t * 17) * 10;
        p.lookY = 0.6; p.pupilY = 1; p.pupilX = -0.4; p.head = 8;
        p.mouth = t % 3 < 1.5 ? "tongue" : "o";
      } else {
        const k = easeOutBack(seg(t, 7.4, 7.8));
        p.propL = "drawing"; p.propR = "";
        holdBeside(p, "L", k); p.aR1 = 30; p.aR2 = -70; // the other hand on his hip
        p.head = -5 * k;
        p.mouth = "grin"; p.eyeMode = "happy"; p.blush = 0.4;
      }
    },
  }));

  b.register("yoyo", (): Action => ({
    name: "yoyo", dur: 7, fps: "high", priority: 1, noLook: true,
    update(b, t, _dt, p) {
      // each throw: the wrist cocks, snaps down, the yo-yo sleeps at the end of the string (that hold is the
      // trick), a tug, and it climbs back into the hand. The arm is out to the side so it hangs clear of his leg.
      const c = t % 1.7, out = c < 0.25 ? 0 : c < 1.15 ? snapIn(seg(c, 0.25, 0.45)) : 1 - leave(seg(c, 1.15, 1.4));
      const cock = env(c, 0, 0.16, 0.2, 0.3), snap = env(c, 0.22, 0.32, 0.36, 0.7), tug = env(c, 1.02, 1.12, 1.16, 1.4);
      const len = 5 + 42 * out;
      p.propR = "yoyo";
      p.aR1 = 76 + 10 * cock - 16 * snap + 12 * tug; p.aR2 = 12 + 26 * cock - 6 * snap + 18 * tug;
      p.aL1 = 22; p.aL2 = -40;
      p.pupilY = 0.1 + 0.8 * out; p.pupilX = 0.7; p.lookX = 0.3; p.lookY = 0.1 + 0.25 * out; p.head = 3 * snap - 2 * tug;
      p.hipY = 2 * snap; p.mouth = c > 0.5 && c < 1.1 ? "smile" : "o";
      const disc = b.rig.svg.querySelector(".prop-yoyo .yoyo-disc");
      const str = b.rig.svg.querySelector(".prop-yoyo .yoyo-string");
      disc?.setAttribute("transform", `translate(0,${(len - 20).toFixed(1)}) rotate(${(t * 900) % 360},0,24)`);
      str?.setAttribute("d", `M0 0 V${(len + 2).toFixed(1)}`);
    },
  }));

  // busy: he's waiting on something for you (the text model loading): his idle hobbies don't cut in
  b.register("coffee", (a?: { text?: string; busy?: boolean }): Action => ({
    name: "coffee", dur: 7, fps: "mid", priority: a?.busy ? 3 : 1,
    enter(b) { if (a?.text) b.say?.(a.text, { ms: 3000 }); },
    update(b, t, dt, p) {
      p.propR = "mug";
      const sipK = Math.max(bump(seg(t, 1.2, 2.8)), bump(seg(t, 4.2, 5.8)));
      p.aR1 = -40 + (-100) * sipK; p.aR2 = -60 + 90 * sipK;
      p.mouth = sipK > 0.6 ? "sip" : t > 3 ? "smile" : "o";
      p.eyeMode = sipK > 0.6 ? "closed" : t > 3 ? "happy" : "normal";
      p.head = -4 * sipK; p.blush = 0.25 * sipK;
      if (every(t, dt, 0.7)) if (sipK < 0.2) { const h = b.handPos("R"); b.fx.emit("steam", h.x, h.y - 22, { vy: -16, life: 0.9, wob: 10, s: 0.8, s1: 1.1 }); }
    },
  }));

  b.register("think", (a?: { text?: string }): Action => ({
    name: "think", dur: 4, fps: "mid", priority: 1, noLook: true,
    enter(b) { if (a?.text !== "") b.say?.(a?.text ?? "Hmm…", { ms: 3600, thought: true }); }, // "": the bubble's shown already
    update(b, t, dt, p) {
      handToMouth(p, "R", 0.85);
      p.aL1 = -50; p.aL2 = -80;
      p.pupilY = -1; p.pupilX = 0.6; p.lookY = -0.3; p.head = -5;
      p.mouth = "flat";
      if (every(t, dt, 3.3)) { const hc = b.headPos(); b.fx.emit("bulb", hc.x + 84, hc.y - 84, { vy: -10, life: 1.2, s: 1.5 }); }
    },
  }));

  // ------------------------------------------------------------ reactions to you
  b.register("pet", (): Action => ({
    name: "pet", dur: 2.6, fps: "high", priority: 4,
    update(b, t, dt, p) {
      const k = easeInOut(seg(t, 0, 0.3)) * (1 - easeInOut(seg(t, 2.2, 2.6)));
      p.eyeMode = "happy"; p.mouth = "smile"; p.blush = 0.8 * k;
      p.head = Math.sin(t * 6) * 8 * k; p.rot = Math.sin(t * 6) * 3 * k;
      p.sy = 1 - 0.04 * k;
      p.aL1 = -30 * k; p.aR1 = -30 * k; p.aL2 = -60 * k; p.aR2 = -60 * k;
      p.lL2 = Math.max(0, Math.sin(t * 8)) * 14 * k;
      if (every(t, dt, 0.5)) b.fx.emit("heart", CX + rand(-40, 40), 120, { vy: -40, life: 1.4, wob: 20, s: 0.8, s1: 1.1 });
    },
  }));

  b.register("poke", (a?: { kind?: "startle" | "giggle" | "huh" }): Action => {
    const kind = a?.kind ?? pick(["startle", "giggle", "huh"]);
    return {
      name: "poke", dur: 1.6, fps: "high", priority: 4,
      enter(b) { const m = b.markPos(); b.fx.emit(kind === "huh" ? "q" : "bang", m.x, m.y, { vy: -20, life: 0.9 }); },
      update(b, t, dt, p) {
        if (kind === "startle") {
          // a flinch (anticipation, small and quick: it's a surprise), a jump on a gravity arc with the
          // arms flung up one after the other, a squash on landing that recoils, a wide-eyed hold,
          // then a relieved exhale
          const T0 = 0.08, AIR = 0.32;
          const flinch = env(t, 0, 0.04, 0.06, 0.1);
          const u = (t - T0) / AIR, air = u > 0 && u < 1 ? arc(u) : 0;
          const l = t - T0 - AIR, sq = l > 0 ? Math.exp(-l * 13) * Math.cos(l * 20) * 0.12 : 0, sqk = Math.max(0, sq) / 0.12;
          const phew = env(t, 1.0, 1.14, 1.28, 1.55);
          p.y = -air * 26 + 2 * flinch;
          p.sy = 1 - 0.08 * flinch + (u > 0 && u < 1 ? 0.08 * Math.abs(1 - 2 * u) : 0) - sq - 0.03 * phew;
          p.sx = 1 / Math.sqrt(p.sy);
          p.headY = 3 * flinch; p.head = 6 * flinch - 2 * air + 4 * phew;
          // arms: the left flies up first and wider, the right 0.08 s later (never twinned)
          const kL = env(t, 0.04, 0.16, 0.55, 0.95), kR = env(t, 0.12, 0.24, 0.62, 1.02);
          p.aL1 = 8 + (126 - 8) * kL; p.aL2 = 6 + (18 - 6) * kL;
          p.aR1 = 8 + (110 - 8) * kR; p.aR2 = 6 + (46 - 6) * kR;
          tuck(p, 0.6 * air + 0.3 * sqk);
          p.eyeMode = t < 0.95 ? "wide" : "normal";
          p.mouth = t < 0.9 ? "open" : phew > 0.2 ? "o" : "smile";
        } else if (kind === "giggle") {
          // three shrugs, each snapped in and held a beat (a shake this fast is a blur at 10 fps),
          // a hand over the mouth, the other hand to the belly a beat later
          p.eyeMode = "happy"; p.mouth = "grin"; p.blush = 0.5 * env(t, 0, 0.15, 1.3, 1.6);
          let sh = 0, side = 0;
          for (let i = 0; i < 3; i++) {
            const s = 0.15 + i * 0.3, k = env(t, s, s + 0.07, s + 0.15, s + 0.27) * (1 - i * 0.2);
            sh += k; side += k * (i % 2 ? -1 : 1);
          }
          p.sy = 1 + 0.03 * sh; p.sx = 1 / Math.sqrt(p.sy);
          p.headY = -2 * sh; p.head = 5 * side; p.rot = 2 * side;
          handToMouth(p, "R", env(t, 0, 0.18, 1.2, 1.5));
          const kL = env(t, 0.08, 0.26, 1.15, 1.5);
          p.aL1 = 8 - 36 * kL; p.aL2 = 6 - 58 * kL;
        } else {
          // "huh?": the eyes go first, a blink, then the head tilts and holds; a hand comes up to
          // the chin a beat behind the head
          if (once(t, dt, 0.08)) b.blinkNow();
          const eye = env(t, 0, 0.06, 1.2, 1.4), tilt = env(t, 0.08, 0.22, 1.2, 1.55), hand = env(t, 0.16, 0.34, 1.15, 1.55);
          p.pupilY = -0.4 * eye; p.pupilX = 0.35 * eye;
          p.head = 14 * tilt; p.lookY = -0.12 * tilt; p.rot = -1.5 * tilt;
          p.eyeMode = "normal"; p.mouth = tilt > 0.5 ? "flat" : "o";
          p.aR1 = 8 + 50 * hand; p.aR2 = 6 + 58 * hand;
        }
      },
    };
  });

  b.register("shh", (a?: { text?: string }): Action => ({
    name: "shh", dur: 3, fps: "mid", priority: 2,
    enter(b) { if (a?.text !== "") b.say?.(a?.text ?? "Shh… you're in a call 🤫", { ms: 2800 }); },
    update(_b, t, _dt, p) {
      const k = easeOutBack(seg(t, 0, 0.4)) * (1 - easeInOut(seg(t, 2.5, 3)));
      handToMouth(p, "R", k);
      const tap = env(t, 0.9, 0.97, 1.0, 1.15) + env(t, 1.25, 1.32, 1.35, 1.5); // tap, tap: "quiet"
      p.aR2 += 10 - 16 * tap;
      p.mouth = "shh"; p.eyes = 1 - 0.3 * k; p.lidTilt = -0.25 * k; p.head = 6 * k + 2 * tap;
      p.sy = 1 - 0.03 * k;
    },
  }));

  // calm "quiet mode" idle while you're in a meeting: sits very still
  b.register("quiet", (): Action => ({
    name: "quiet", dur: Infinity, fps: "low", priority: 0, blend: 0.8, lookWeight: 0.3,
    update(_b, t, _dt, p) {
      sit(p, t, 0.15);
      p.aL1 = -6; p.aR1 = -6; p.aL2 = -30; p.aR2 = -30;
      p.mouth = "flat";
    },
  }));

  b.register("hideDuck", (): Action => ({
    name: "hideDuck", dur: 0.5, fps: "high", priority: 8,
    update(_b, t, _dt, p) {
      const k = easeInOut(t / 0.5);
      p.y = k * 120; p.sy = 1 - 0.1 * bump(t / 0.5); p.eyeMode = "squint";
    },
  }));

  b.register("popUp", (): Action => ({
    name: "popUp", dur: 0.8, fps: "high", priority: 3,
    update(_b, t, _dt, p) {
      const k = easeOutBack(seg(t, 0, 0.6));
      p.y = (1 - k) * 120; p.sy = 1 + 0.08 * bump(seg(t, 0.3, 0.8)); p.mouth = "smile";
    },
  }));
}
