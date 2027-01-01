// What he does while you point at a line in his menu: he shows you what it is before you pick it.
// Each is one of his own actions, held at the moment that says it (`hold`, seconds in), going round a part
// of it (`loop`), or carrying on. Silent, and on the spot: the menu stands beside him.
import { characterStateForAction } from "../../shared/character-state.ts";
import type { Action, Buddy } from "../buddy";

/** a small landscape, for the photo he holds up */
const PHOTO = `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 92 70"><path fill="#bfe0f2" d="M0 0h92v70H0z"/><circle cx="68" cy="18" r="8" fill="#f4c542"/><path fill="#7a9e87" d="M0 52 26 24l20 22 14-12 32 26v10H0z"/><path fill="#4f7a5e" d="M0 60q28-14 50-3t42-3v16H0z"/></svg>')}`;

interface Pose { play: string; args?: object; hold?: number; loop?: [number, number] }
export const POSES = {
  focus: { play: "focus" },
  note: { play: "doodle", args: { quiet: true } },
  camera: { play: "camera", hold: 1 }, // up and lined up, just before the click
  words: { play: "holdSign", args: { text: "Abc", dur: 1e6 } },
  quiet: { play: "shh", args: { text: "" }, loop: [0.6, 2.4] }, // tap, tap, and a wait
  sleep: { play: "sleep" },
  juggle: { play: "juggle" },
  wrench: { play: "holdUp", args: { prop: "wrench", dur: 1e6 } },
  ask: { play: "holdSign", args: { text: "?", dur: 1e6 } },
  wave: { play: "wave", loop: [0.76, 0.76 + 0.8667] }, // two whole waves of the hand
  drink: { play: "drink", loop: [1.2, 2.75] },
  sun: { play: "weather", args: { kind: "sun", text: "" }, hold: 2 },
  photo: { play: "showPhoto", args: { src: PHOTO, dur: 1e6 } },
  phone: { play: "holdPhone" },
  place: { play: "holdPlace", hold: 2.3 },
  thumb: { play: "gotIt", hold: 0.7 },
  music: { play: "music" },
  party: { play: "celebrate", hold: 2.3 }, // the three hops, then arms up
  files: { play: "grab", args: { prop: "stack" }, hold: 2.4 },
  // (the pages of his window, src/panel/him.ts)
  read: { play: "read" },
  paper: { play: "news", args: { dur: 1e6 }, hold: 1.5 }, // before he lowers it to talk
} satisfies Record<string, Pose>;
export type PoseId = keyof typeof POSES;

/** `away`: which side of him is clear of the menu (1 right, -1 left): what he holds goes there. */
export interface PoseArgs { pose?: PoseId; away?: number }

/** The pose as an action of its own, for "menuHold". null: there's no such action here. */
export function posed(b: Buddy, { pose, away }: PoseArgs): Omit<Action, "name" | "priority"> | null {
  const P: Pose | undefined = pose && POSES[pose];
  const a = P && b.make(P.play, P.args);
  if (!P || !a) return null;
  let at = 0;
  // his actions may say a line of their own: not for pointing at something
  const hush = (f: () => void) => { const say = b.say; b.say = undefined; try { f(); } finally { b.say = say; } };
  const me: Omit<Action, "name" | "priority"> = {
    characterState: a.characterState ?? characterStateForAction({ action: P.play }),
    dur: Infinity, fps: a.fps, blend: Math.min(a.blend ?? 0.22, 0.3), scene: a.scene,
    noLook: a.noLook, noBlink: a.noBlink, lookWeight: a.lookWeight,
    enter() { hush(() => a.enter?.(b)); if (away) b.facing = away; },
    update(_b, _t, dt, p) {
      at += dt;
      if (P.loop && at >= P.loop[1]) at = P.loop[0] + (at - P.loop[1]) % (P.loop[1] - P.loop[0]);
      const held = P.hold !== undefined && at >= P.hold;
      if (held) { at = P.hold!; me.fps = "idle"; } // nothing moves but his breath: no need for more frames
      hush(() => { a.update(b, at, held ? 0 : dt, p); });
    },
    exit() { a.exit?.(b); },
  };
  return me;
}
