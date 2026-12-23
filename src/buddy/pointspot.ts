// Where he has to be to point at something on the screen. Pure geometry (no window), in screen px.
import type { Rect } from "./screens";

/** The tip of his foam finger from his feet, in rig px, facing right (measured: npm run film -- point).
 *  Level: arm straight out. Up: arm raised, finger over his head. */
export const TIP = { level: { x: 113, y: -68 }, up: { x: 99, y: -243 } };
/** His body from his feet, in rig px: half his width, and how tall he is with his hair. */
const HALF = 92, TALL = 255;

export interface Stand { fx: number; fy: number; face: 1 | -1; how: "level" | "up"; floor: boolean;
  /** how far his arm points below level (deg): things on the taskbar are lower than his hand */
  down: number; }

/** Beside the thing, his finger just short of its edge. Near the top of the screen, where his head
 *  wouldn't fit, he's below it with his arm up. `from`: where he is now (he takes the nearer side). */
export function standFor(t: Rect, work: Rect, s: number, from: number): Stand {
  const cy = t.y + t.h / 2, gap = 12 * s, floor = work.y + work.h;
  const left = t.x - gap - (TIP.level.x + HALF) * s >= work.x;
  const right = t.x + t.w + gap + (TIP.level.x + HALF) * s <= work.x + work.w;
  const headFits = cy - (TALL + TIP.level.y) * s >= work.y + 6;
  if (headFits && (left || right)) {
    const face: 1 | -1 = left && (!right || from < t.x + t.w / 2) ? 1 : -1;
    const edge = face > 0 ? t.x - gap : t.x + t.w + gap;
    const fy = Math.min(floor, cy - TIP.level.y * s);
    const down = Math.min(40, Math.max(0, (Math.atan2(cy - fy - TIP.level.y * s, TIP.level.x * s) * 180) / Math.PI));
    // (an arm pointing down doesn't reach as far to the side)
    const reach = TIP.level.x * Math.cos((down * Math.PI) / 180);
    return { fx: edge - face * reach * s, fy, face, how: "level", floor: fy >= floor - 1, down };
  }
  // under it: at its middle, or a little way in from the near end when it's wide
  const inset = Math.min(t.w / 2, 60 * s);
  const x = Math.min(t.x + t.w - inset, Math.max(t.x + inset, from));
  const face: 1 | -1 = x - (TIP.up.x + HALF) * s >= work.x ? 1 : -1;
  const fy = Math.min(floor, t.y + t.h + gap - TIP.up.y * s);
  return { fx: Math.min(work.x + work.w - HALF * s, Math.max(work.x + HALF * s, x - face * TIP.up.x * s)), fy, face, how: "up", floor: fy >= floor - 1, down: 0 };
}
