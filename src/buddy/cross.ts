// Walking from one screen to the one beside it.
//
// He never stands across the gap: two screens can have different scaling (125 % vs 100 %) and
// floor heights, so a window spanning both drew him at the wrong size on one side, with his legs
// below the shorter screen's bottom edge: cut in half and stuck. Instead he walks *off* this
// screen's edge (clipped cleanly at the bezel), then *onto* the next one from its edge, at its own
// floor and scaling, as if he'd walked behind the bezel.
import type { Buddy } from "./buddy";
import type { Monitor } from "./world";
import { CX } from "./rig";
import { rand } from "./pose";

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Returns true when he made it onto `dest`. */
export async function walkAcross(b: Buddy, here: Monitor, dest: Monitor, dir: number): Promise<boolean> {
  const w = b.world;
  const half = CX + 16; // half his box plus a little, in rig px
  try {
    w.pin = here;
    const edgeA = dir > 0 ? here.bounds.x + here.bounds.w : here.bounds.x;
    const off = await b.play("walk", { x: edgeA + dir * half * w.scale, maxT: 30 }, { force: true });
    if (!off) {
      // interrupted on the way out: step back fully onto this screen
      w.fx = Math.min(here.work.x + here.work.w - half * w.scale, Math.max(here.work.x + half * w.scale, w.fx));
      return false;
    }
    // just outside the next screen's near edge, at its floor and its scaling
    w.pin = dest;
    const s = w.scale;
    const edgeB = dir > 0 ? dest.bounds.x : dest.bounds.x + dest.bounds.w;
    w.fx = edgeB - dir * half * s;
    w.fy = w.floorY(w.fx); w.vx = 0; w.vy = 0; w.surface = { kind: "floor" };
    w.applyPosition(true);
    await sleep(150); // the window moves to that screen (he's hidden for that moment)
    const d = dest.work;
    const destX = dir > 0 ? d.x + rand(180, 420) * s : d.x + d.w - rand(180, 420) * s;
    await b.play("walk", { x: destX, maxT: 30 }, { force: true });
    // if that walk was cut short he may still be half outside: put him fully on the screen
    w.fx = Math.min(d.x + d.w - half * s, Math.max(d.x + half * s, w.fx));
    return true;
  } finally {
    w.pin = null;
    w.applyPosition();
  }
}
