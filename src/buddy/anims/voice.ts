// "Hey buddy": his body during a conversation (the outline round him is buddy/aura.ts). He perks up,
// listens with his head tilted, looks up to think, nods when it's done, and then he's listening
// again: one action holds the whole conversation and only "bye" ends it.
//
// The state can change at any moment, so no pose is ever cut to: each state only says where things
// should be, and a spring per channel takes them there from wherever they are.
import { characterStateForVoice, type CharacterState } from "../../shared/character-state.ts";
import type { Action, Buddy } from "../buddy";
import type { VoiceNow, VoiceState } from "../aura";
import { Spring, arc, env, seg, type Pose } from "../pose";

export type { VoiceNow, VoiceState };

const CHANNELS = ["sx", "sy", "y", "rot", "torso", "head", "headX", "headY", "lookX", "lookY", "pupilX", "pupilY", "eyes", "lidTilt", "blush", "aL1", "aL2", "aR1", "aR2"] as const;
/** [stiffness, damping]: the eyes get there first, then the head, and the arms trail in last. */
const FEEL = (c: (typeof CHANNELS)[number]): [number, number] =>
  c.startsWith("pupil") ? [900, 60] : c === "eyes" || c === "lidTilt" ? [500, 44] : c.startsWith("a") ? [120, 17] : c === "sx" || c === "sy" || c === "y" ? [420, 30] : [170, 21];

export function registerVoice(b: Buddy) {
  b.register("voice", (a: { get: () => VoiceNow; calm?: boolean }): Action => {
    let spr: Spring[] | null = null;
    let st: VoiceState = "listen", at = 0, lvl = 0;
    let tilt = 1; // which way he tilts his head to listen: the other way each turn
    return {
      characterState: (): CharacterState => characterStateForVoice(st),
      name: "voice", dur: Infinity, fps: "high", priority: 5, blend: 0.14, noLook: true,
      enter(b) { if (!a.calm) { b.rig.impulse("hair", 0.8); b.rig.impulse("glasses", 0.5); } b.blinkNow(); },
      update(b, t, dt, p) {
        const now = a.get();
        if (now.state !== st) {
          if (now.state === "listen") tilt = -tilt;
          if (now.state === "done" && !a.calm) b.rig.impulse("hair", 0.5);
          st = now.state; at = t;
          b.blinkNow();
        }
        if (st === "bye") return true;
        const s = t - at;
        lvl += (now.level - lvl) * (1 - Math.exp(-dt * (now.level > lvl ? 22 : 6)));

        // what he settles into between everything: listening, to you
        const ear = (k: number) => {
          p.head += 6 * tilt * k; p.headX += 2.5 * tilt * k; p.torso += 1.5 * tilt * k; p.lookX += 0.12 * tilt * k;
          p.pupilY -= 0.06 * k; p.eyes *= 1 + 0.04 * k; p.headY -= 1.5 * k;
        };
        p.mouth = "smile";
        if (st === "listen") {
          ear(1);
          // leans in to what you're saying, a small nod now and then while you talk
          p.headY += lvl * 2; p.eyes += lvl * 0.04; p.head += lvl * 2 * tilt;
          p.headY += 3 * arc(seg(s % 2.6, 2.1, 2.5)) * (lvl > 0.15 ? 1 : 0);
        } else if (st === "think") {
          const side = -tilt;
          p.pupilX = 0.5 * side; p.pupilY = -0.85; p.lookX = 0.3 * side; p.lookY = -0.45;
          p.head = -4 * side + Math.sin(s * 1.7) * 1.6; p.headY = -2; p.torso = -1.5 * side;
          p.mouth = "flat"; p.lidTilt = -0.12;
        } else if (st === "do") {
          // head down, getting on with it
          p.pupilY = 0.45; p.lookY = 0.25; p.headY = 2 + Math.abs(Math.sin(s * 6.5)) * 1.4; p.head = Math.sin(s * 3.25) * 2;
          p.pupilX = Math.sin(s * 3.25) * 0.35; p.lidTilt = -0.25;
          p.aL1 = 14; p.aR1 = 14; p.aL2 = -26; p.aR2 = -26;
        } else if (st === "done") {
          // one clear nod: up a touch, down, and back to you
          const up = env(s, 0, 0.08, 0.1, 0.18), down = env(s, 0.12, 0.22, 0.3, 0.5), glad = env(s, 0.1, 0.25, 0.95, 1.3);
          p.headY += -3 * up + 7 * down; p.lookY += -0.15 * up + 0.5 * down; p.sy *= 1 + 0.025 * up - 0.02 * down;
          p.blush = 0.5 * glad;
          if (glad > 0.5) { p.eyeMode = "happy"; p.mouth = "grin"; }
          ear(seg(s, 0.9, 1.2));
        } else {
          // huh: both hands up, head over, then he waits for you to say it again
          const k = env(s, 0, 0.2, 0.75, 1.15);
          p.aL1 = 8 + 30 * k; p.aR1 = 8 + 30 * k; p.aL2 = 6 + 62 * k; p.aR2 = 6 + 62 * k;
          p.head = -10 * tilt * k; p.headX = -2 * tilt * k; p.headY = -1.5 * k; p.sy *= 1 + 0.02 * k; p.lidTilt = 0.35 * k;
          if (k > 0.3) p.mouth = "wavy";
          ear(1 - k);
        }
        // hearing his name: a small dip, then up on his toes
        if (!a.calm) {
          const dip = env(t, 0, 0.05, 0.06, 0.12), up = env(t, 0.1, 0.2, 0.26, 0.5);
          p.sy *= 1 - 0.07 * dip + 0.06 * up; p.sx *= 1 + 0.05 * dip - 0.03 * up; p.y -= 7 * arc(seg(t, 0.09, 0.33));
          if (t < 0.5) { p.eyeMode = "wide"; p.mouth = "o"; }
        }
        spr ??= CHANNELS.map((c) => { const [k, d] = FEEL(c); return new Spring(b.pose[c], k, d); });
        CHANNELS.forEach((c, i) => { (p as Pose)[c] = spr![i].step(p[c], dt); });
      },
    };
  });
}
