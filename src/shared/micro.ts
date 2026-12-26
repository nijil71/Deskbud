// Pure helpers for the panel and menu micro-interactions. DOM wiring lives next to the UI;
// these stay free of the document so the geometry and timing can be unit-tested.

export const HOLD_MS = 1500;
export const HOLD_DRAIN_MS = 200;
export const TIP_FIRST_MS = 450;
export const TIP_WARM_MS = 400;
export const COPY_SWAP_MS = 180;
export const COPY_HOLD_MS = 720;
export const COLLAPSE_MS = 200;
export const SHAKE_MS = 300;
export const PILL_MS = 200;

export interface Pt { x: number; y: number }
export interface Box { left: number; top: number; right: number; bottom: number }

/** True when (px, py) sits inside triangle ABC, edges included. Degenerate triangles count as outside. */
export function pointInTriangle(px: number, py: number, ax: number, ay: number, bx: number, by: number, cx: number, cy: number): boolean {
  const area = (x1: number, y1: number, x2: number, y2: number, x3: number, y3: number) =>
    (x1 - x3) * (y2 - y3) - (x2 - x3) * (y1 - y3);
  const d1 = area(px, py, ax, ay, bx, by);
  const d2 = area(px, py, bx, by, cx, cy);
  const d3 = area(px, py, cx, cy, ax, ay);
  const hasNeg = d1 < 0 || d2 < 0 || d3 < 0;
  const hasPos = d1 > 0 || d2 > 0 || d3 > 0;
  if (Math.abs(area(ax, ay, bx, by, cx, cy)) < 1e-6) return false;
  return !(hasNeg && hasPos);
}

export type SubSide = "left" | "right" | "above" | "below";

/** The two corners of the submenu edge that faces the parent item. */
export function submenuGate(sub: Box, side: SubSide): [Pt, Pt] {
  if (side === "right") return [{ x: sub.left, y: sub.top }, { x: sub.left, y: sub.bottom }];
  if (side === "left") return [{ x: sub.right, y: sub.top }, { x: sub.right, y: sub.bottom }];
  if (side === "below") return [{ x: sub.left, y: sub.top }, { x: sub.right, y: sub.top }];
  return [{ x: sub.left, y: sub.bottom }, { x: sub.right, y: sub.bottom }];
}

/** Safe-triangle hover guard: last point on the parent, plus the submenu's near edge. */
export function inSafeTriangle(px: number, py: number, from: Pt, sub: Box, side: SubSide): boolean {
  const [a, b] = submenuGate(sub, side);
  return pointInTriangle(px, py, from.x, from.y, a.x, a.y, b.x, b.y);
}

export function pointInBox(px: number, py: number, box: Box, pad = 0): boolean {
  return px >= box.left - pad && px <= box.right + pad && py >= box.top - pad && py <= box.bottom + pad;
}

export type HoldPhase = "idle" | "holding" | "draining" | "done";
export interface Hold { phase: HoldPhase; t0: number; from: number }

export const holdIdle = (): Hold => ({ phase: "idle", t0: 0, from: 0 });

export function holdProgress(h: Hold, now: number, holdMs = HOLD_MS, drainMs = HOLD_DRAIN_MS): number {
  if (h.phase === "idle") return 0;
  if (h.phase === "done") return 1;
  if (h.phase === "holding") return Math.min(1, h.from + (now - h.t0) / holdMs);
  return Math.max(0, h.from * (1 - (now - h.t0) / drainMs));
}

export function holdDown(h: Hold, now: number): Hold {
  if (h.phase === "done") return h;
  return { phase: "holding", t0: now, from: holdProgress(h, now) };
}

export function holdUp(h: Hold, now: number): Hold {
  if (h.phase !== "holding") return h;
  const p = holdProgress(h, now);
  if (p >= 1) return { phase: "done", t0: now, from: 1 };
  return { phase: "draining", t0: now, from: p };
}

/** Advance a hold: full fill fires once; a drain that reaches 0 returns to idle. */
export function holdTick(h: Hold, now: number): Hold {
  if (h.phase === "holding" && holdProgress(h, now) >= 1) return { phase: "done", t0: now, from: 1 };
  if (h.phase === "draining" && holdProgress(h, now) <= 0) return holdIdle();
  return h;
}

export interface TipWarmth { visible: boolean; leftAt: number }

/** First hover waits; while the group is warm, neighbours show at once. */
export function tipWait(w: TipWarmth, now: number, firstMs = TIP_FIRST_MS, warmMs = TIP_WARM_MS): number {
  if (w.visible) return 0;
  if (w.leftAt > 0 && now - w.leftAt < warmMs) return 0;
  return firstMs;
}

export function tipLeave(now: number): TipWarmth {
  return { visible: false, leftAt: now };
}

export function tipShow(): TipWarmth {
  return { visible: true, leftAt: 0 };
}

/** Active-pill box in the track's own coordinates, including its scroll. */
export function pillBox(
  track: { left: number; top: number; scrollLeft: number; scrollTop: number },
  item: { left: number; top: number; width: number; height: number },
) {
  return {
    x: item.left - track.left + track.scrollLeft,
    y: item.top - track.top + track.scrollTop,
    w: item.width,
    h: item.height,
  };
}

/** Concentric nested corners: outer radius = inner radius + padding. */
export function concentricOuter(inner: number, padding: number): number {
  return Math.max(0, inner) + Math.max(0, padding);
}

const normTip = (s: string) => s.replace(/\s+/g, " ").trim().toLowerCase();

/** True when a tooltip only restates the control's own visible label. */
export function tipRestatesLabel(tip: string, visible: string): boolean {
  const t = normTip(tip), v = normTip(visible);
  return !!t && !!v && t === v;
}

/** Keep the active pill only while its tab still has a real box. */
export function keepPill(active: boolean, width: number, height: number): boolean {
  return active && width > 0 && height > 0;
}

export function concentricInner(outer: number, padding: number): number {
  return Math.max(0, outer - Math.max(0, padding));
}
