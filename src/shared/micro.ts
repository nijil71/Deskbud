// Pure helpers for the panel's micro-interactions. DOM wiring lives next to the UI;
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
