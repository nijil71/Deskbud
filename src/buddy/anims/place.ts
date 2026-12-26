// He holds your place (buddy/place.ts): a book shut on its ribbon while you're gone, opened at the
// ribbon when you're back.
import type { Buddy, Action } from "../buddy";
import { easeInOut, easeOutBack, env, once, seg, snapIn } from "../pose";
import { holdFront } from "./util";
import { CX, GROUND } from "../rig";

export function registerPlace(b: Buddy) {
  // You're back: the book comes out shut, a dip, it snaps open at the ribbon, a tap-tap on the line
  // with his free hand, then he looks up at you and holds.
  b.register("yourPlace", (a?: { onOpen?: () => void }): Action => {
    let opened = false;
    return {
      name: "yourPlace", dur: 4.2, fps: "mid", priority: 2, noLook: true, blend: 0.18,
      update(b, t, _dt, p) {
        const out = easeOutBack(seg(t, 0, 0.3));
        const dip = env(t, 0.42, 0.56, 0.6, 0.72);            // anticipation: squeezes it shut, down
        const open = snapIn(seg(t, 0.64, 0.8));
        const pop = env(t, 0.64, 0.74, 0.78, 1.02);           // the stretch as it opens
        const down = easeInOut(seg(t, 3.8, 4.2));
        holdFront(p, Math.min(1.05, out) * (1 - down));
        p.propR = t < 0.1 || down > 0.55 ? "" : t < 0.68 ? "bookShut" : "bookPlace";
        p.sy = 1 - 0.06 * dip + 0.045 * pop; p.sx = 1 / Math.sqrt(p.sy); p.y = 4 * dip - 5 * pop;
        // reads down to it, finds it, then up at you
        const up = easeInOut(seg(t, 2.05, 2.25));
        p.lookY = 0.5 * (1 - up); p.pupilY = 0.9 * (1 - up); p.pupilX = 0.55 * open * (1 - up);
        p.head = 5 * (1 - up) - 5 * up + 7 * env(t, 2.5, 2.62, 2.68, 2.9);
        // the free hand: off the cover, tap, tap, and back
        const off = easeInOut(seg(t, 1.0, 1.2)) * (1 - easeInOut(seg(t, 1.95, 2.2)));
        const tap = Math.max(env(t, 1.24, 1.32, 1.36, 1.46), env(t, 1.52, 1.6, 1.68, 1.8));
        p.aL1 += (-52 + 16 * tap - p.aL1) * off; p.aL2 += (-88 + 12 * tap - p.aL2) * off;
        p.eyeMode = t > 0.68 && t < 1.05 ? "wide" : up > 0.6 ? "happy" : "normal";
        p.mouth = t > 0.68 && t < 1.05 ? "o" : up > 0.6 ? "grin" : "smile";
        if (t >= 0.68 && !opened) {
          opened = true;
          b.rig.impulse("hair", 0.7);
          for (const s of [-1, 1]) b.fx.emit("spark2", CX + s * 44, GROUND - 96, { vx: s * 46, vy: -34, life: 0.45, s: 0.9 });
          a?.onOpen?.();
        }
      },
    };
  });

  // You're off: he runs his eyes to your line, drops the ribbon in, claps the book shut and hugs it. Safe.
  b.register("holdPlace", (): Action => ({
    name: "holdPlace", dur: 3, fps: "mid", priority: 2, noLook: true, blend: 0.18,
    update(b, t, dt, p) {
      const out = easeOutBack(seg(t, 0, 0.3)), down = easeInOut(seg(t, 2.6, 3));
      const wind = env(t, 0.72, 0.9, 0.94, 1.02), clap = env(t, 0.96, 1.0, 1.08, 1.3);
      const hug = easeOutBack(seg(t, 1.25, 1.55)) * (1 - down);
      holdFront(p, Math.min(1.05, out) * (1 - down));
      p.propR = t < 0.1 || down > 0.55 ? "" : t < 1.0 ? "bookPlace" : "bookShut";
      p.aL1 += 26 * wind - 6 * clap - 10 * hug; p.aR1 += 20 * wind - 6 * clap - 8 * hug; // hands part, then meet
      p.sy = 1 + 0.03 * wind - 0.07 * clap; p.sx = 1 / Math.sqrt(p.sy); p.y = -4 * wind + 4 * clap;
      const up = easeInOut(seg(t, 1.3, 1.5));
      p.lookY = 0.5 * (1 - up); p.pupilY = 0.9 * (1 - up); p.pupilX = t < 0.7 ? -0.6 + 1.2 * snapIn(seg(t, 0.35, 0.5)) : 0;
      p.head = 5 * (1 - up) + 8 * env(t, 1.75, 1.88, 1.94, 2.15);
      p.eyeMode = clap > 0.4 ? "closed" : up > 0.6 ? "happy" : "normal"; p.mouth = "smile"; // a grin would sit behind the book
      if (once(t, dt, 1.0)) { b.rig.impulse("hair", 0.8); for (const s of [-1, 1]) b.fx.emit("spark2", CX + s * 40, GROUND - 84, { vx: s * 46, vy: -20, life: 0.4, s: 0.8 }); }
    },
  }));
}
