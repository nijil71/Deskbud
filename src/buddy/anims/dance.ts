// The dance action: plays buddy/dance.ts moves on the live beat from services/rhythm.ts, picking a
// style that fits the song every 8 bars and blending into it over a beat.
import type { Action, Buddy } from "../buddy";
import type { Pose } from "../pose";
import { dancePose, chooseStyle, SECTION, type Pick, type Style } from "../dance";
import { rhythm } from "../../services/rhythm";
import { CX } from "../rig";

const MIX = ["x", "y", "rot", "sx", "sy", "torso", "hipY", "head", "headX", "headY", "lookX", "lookY", "aL1", "aL2", "aR1", "aR2", "lL1", "lL2", "lR1", "lR2"] as const;

/** One frame of the dance, blending from `prev` into `pick` over the first beat of a section. */
export function danceFrame(p: Pose, prev: Pick | null, pick: Pick, counted: number, energy: number, sinceDrop: number) {
  const ctx = { energy, sinceDrop };
  const into = counted * pick.mul - Math.floor((counted * pick.mul) / SECTION) * SECTION; // beats into this section
  if (prev && (prev.style !== pick.style || prev.mul !== pick.mul) && into < 1) {
    const a = { ...p }, b = { ...p };
    dancePose(a, prev.style, counted * prev.mul, ctx);
    dancePose(b, pick.style, counted * pick.mul, ctx);
    const k = into * into * (3 - 2 * into);
    for (const key of MIX) (p as any)[key] = a[key] + (b[key] - a[key]) * k;
    const from = k < 0.5 ? a : b;
    p.eyeMode = from.eyeMode; p.mouth = from.mouth;
  } else dancePose(p, pick.style, counted * pick.mul, ctx);
}

export function registerDance(b: Buddy) {
  b.register("dance", (): Action => {
    let pick: Pick | null = null, prev: Pick | null = null;
    let section = -Infinity, lastBeat = -1;
    let style: Style = "groove";
    return {
      name: "dance", dur: Infinity, fps: "mid", priority: 1, noLook: true, blend: 0.35,
      update(b, _t, _dt, p) {
        const now = performance.now();
        if (!b.musicOn || !rhythm.grooving(now)) return true; // music stopped or lost the beat: done
        const counted = rhythm.clock.beats(now);
        const mulNow = pick?.mul ?? 1;
        const sec = Math.floor((counted * mulNow) / SECTION);
        if (sec !== section) {
          // every 8 bars: does another dance fit better now (the intro became the chorus)?
          prev = pick;
          pick = chooseStyle(rhythm.feel.f);
          style = pick.style;
          section = Math.floor((counted * pick.mul) / SECTION);
        }
        const sinceDrop = counted - rhythm.dropBeat;
        danceFrame(p, prev, pick!, counted, rhythm.energy, sinceDrop);

        // little extras on the beat
        const whole = Math.floor(counted * pick!.mul);
        if (whole !== lastBeat) {
          lastBeat = whole;
          if (style === "rock") b.rig.impulse("hair", 0.5 + 0.5 * rhythm.energy);
          else if (style === "bounce") b.rig.impulse("hair", 0.25);
          if (whole % 8 === 0) {
            const hc = b.headPos();
            b.fx.emit("note", hc.x + (whole % 16 === 0 ? -70 : 70), hc.y - 20, { vx: (Math.random() - 0.5) * 30, vy: -40, life: 1.8, wob: 30, s: 0.9 });
          }
          if (sinceDrop >= 0 && sinceDrop < 1) b.fx.burst("star", CX, 170, 6, 160);
        }
      },
    };
  });
}
