// Pure Focus-dial math: face ids, progress fractions, and SVG coordinates.
// The panel draws the faces; these helpers stay free of the document so they can be unit-tested.

export const FOCUS_FACES = ["dots", "arc", "wave", "breathe"] as const;
export type FocusFace = (typeof FOCUS_FACES)[number];
export type FocusDialTheme = "dark" | "ink";

export const FOCUS_FACE_DEFAULT: FocusFace = "dots";
export const FOCUS_DIAL_THEME_DEFAULT: FocusDialTheme = "dark";

export const DIAL_DOTS = 60;
export const DIAL_VIEW = 200;
export const DIAL_CX = 100;
export const DIAL_CY = 100;
export const DIAL_DOT_R = 86;
export const DIAL_ARC_R = 88;
export const DIAL_ORBIT_R = 90;

export const FOCUS_FACE_LABEL: Record<FocusFace, string> = {
  dots: "Dots",
  arc: "Arc",
  wave: "Wave",
  breathe: "Breathe",
};

export function normalizeFocusFace(v: unknown): FocusFace {
  return typeof v === "string" && (FOCUS_FACES as readonly string[]).includes(v) ? (v as FocusFace) : FOCUS_FACE_DEFAULT;
}

export function normalizeFocusDialTheme(v: unknown): FocusDialTheme {
  return v === "ink" || v === "dark" ? v : FOCUS_DIAL_THEME_DEFAULT;
}

export function clamp01(n: number): number {
  if (!Number.isFinite(n)) return 0;
  return Math.min(1, Math.max(0, n));
}

/** Remaining share of the round, 0..1. Idle or a missing total counts as a full dial. */
export function remainingFrac(remaining: number, total: number, idle = false): number {
  if (idle) return 1;
  if (!Number.isFinite(remaining) || !Number.isFinite(total) || total <= 0) return 0;
  return clamp01(remaining / total);
}

/** How many of the 60 perimeter dots still stand for remaining time. */
export function dotsLit(remaining: number, n = DIAL_DOTS): number {
  const count = Number.isFinite(n) && n > 0 ? Math.round(n) : DIAL_DOTS;
  return Math.round(clamp01(remaining) * count);
}

export function arcCircumference(r = DIAL_ARC_R): number {
  return 2 * Math.PI * r;
}

/** Stroke dashoffset for a remaining-time arc that starts full and drains to empty. */
export function arcDashoffset(remaining: number, circumference = arcCircumference()): number {
  const c = Number.isFinite(circumference) && circumference > 0 ? circumference : arcCircumference();
  return c * (1 - clamp01(remaining));
}

/** Point on the dial at `turns` clockwise from 12 o'clock. `turns` is a 0..1 share of the circle. */
function clockPoint(cx: number, cy: number, r: number, turns: number): { x: number; y: number } {
  const a = clamp01(turns) * Math.PI * 2;
  return { x: cx + r * Math.sin(a), y: cy - r * Math.cos(a) };
}

/** Leading-dot position: the moving tip of the remaining-time arc, clockwise from 12 o'clock. */
export function arcLead(cx: number, cy: number, r: number, remaining: number): { x: number; y: number } {
  return clockPoint(cx, cy, r, remaining);
}

/** Tip of the rendered arc: visible stroke length is circumference minus dashoffset, clockwise from 12. */
export function arcStrokeTip(cx: number, cy: number, r: number, remaining: number, circumference = arcCircumference(r)): { x: number; y: number } {
  const c = Number.isFinite(circumference) && circumference > 0 ? circumference : arcCircumference(r);
  const visible = c - arcDashoffset(remaining, c);
  return clockPoint(cx, cy, r, visible / c);
}

/** Liquid fill 0..1. Clamped so a bad fraction never draws outside the dial. */
export function waveLevel(frac: number): number {
  return clamp01(frac);
}

export function dotPoint(i: number, n = DIAL_DOTS, r = DIAL_DOT_R, cx = DIAL_CX, cy = DIAL_CY): { x: number; y: number } {
  const a = -Math.PI / 2 + (i / n) * Math.PI * 2;
  return { x: cx + r * Math.cos(a), y: cy + r * Math.sin(a) };
}

/** Closed wavy ring used by the breathing face. */
export function wavyRingPath(cx: number, cy: number, r: number, lobes: number, amp: number, phase: number, steps = 128): string {
  const n = Math.max(24, steps | 0);
  let d = "";
  for (let i = 0; i <= n; i++) {
    const t = (i / n) * Math.PI * 2;
    const rr = r + amp * Math.sin(lobes * t + phase);
    const x = cx + rr * Math.cos(t);
    const y = cy + rr * Math.sin(t);
    d += `${i ? "L" : "M"}${x.toFixed(2)} ${y.toFixed(2)}`;
  }
  return `${d}Z`;
}

/** Horizontal sine band clipped by the dial. `level` is the fill from the bottom, 0..1. */
export function waveFillPath(level: number, phase: number, amp = 3.4, waves = 3, size = DIAL_VIEW): string {
  const y0 = size * (1 - waveLevel(level));
  return `${waveStrokePath(level, phase, amp, waves, size)} L${size} ${size} L0 ${size} Z`;
}

/** One thin undulating sine line at the current fill level. */
export function waveStrokePath(level: number, phase: number, amp = 2.2, waves = 3, size = DIAL_VIEW, yOff = 0): string {
  const y0 = size * (1 - waveLevel(level)) + yOff;
  const step = 3;
  let d = `M0 ${y0.toFixed(2)}`;
  for (let x = 0; x <= size; x += step) {
    const y = y0 + amp * Math.sin((x / size) * Math.PI * 2 * waves + phase);
    d += ` L${x.toFixed(2)} ${y.toFixed(2)}`;
  }
  return d;
}

export function formatDialTime(ms: number): string {
  const s = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export function dialStatus(phase: string, paused: boolean): string {
  if (phase === "idle") return "Ready";
  if (paused) return "Paused";
  if (phase === "work") return "Focus";
  return "Break";
}
