// Pure helpers for the UI polish pass: parsers, patient validation, undo, scroll fades,
// directional slides, and magnetic edge snap. DOM wiring lives next to the UI.

export const SNAP_PX = 14;
export const UNDO_MS = 5000;
export const PRESS_MS = 80;
export const SLIDE_MS = 160;
export const SLIDE_PX = 10;
export const FADE_PX = 18;
export const EASE_OUT = "cubic-bezier(0.22, 1, 0.36, 1)";

/** Accept hex with or without `#`, 3/6/8 digits, and surrounding whitespace. */
export function normalizeHex(raw: string): string | null {
  let s = raw.trim().replace(/^#/, "").replace(/\s+/g, "");
  if (/^[0-9a-fA-F]{3}$/.test(s)) s = s.split("").map((c) => c + c).join("");
  if (/^[0-9a-fA-F]{6}$/.test(s) || /^[0-9a-fA-F]{8}$/.test(s)) return `#${s.toLowerCase()}`;
  return null;
}

/** Parse a focus length into minutes. Accepts `25`, `25m`, `25:00`, `1h 30m`, `90s`. */
export function parseDuration(raw: string): number | null {
  const s = raw.trim().toLowerCase().replace(/\s+/g, " ");
  if (!s) return null;

  const clock = s.match(/^(\d+):(\d{1,2})(?::(\d{1,2}))?$/);
  if (clock) {
    if (clock[3] != null) {
      const h = +clock[1], m = +clock[2], sec = +clock[3];
      if (m > 59 || sec > 59) return null;
      return h * 60 + m + sec / 60;
    }
    const m = +clock[1], sec = +clock[2];
    if (sec > 59) return null;
    return m + sec / 60;
  }

  const re = /(\d+(?:\.\d+)?)\s*(h|hr|hrs|hour|hours|m|min|mins|minute|minutes|s|sec|secs|second|seconds)?/g;
  let mins = 0, matched = false;
  let hit: RegExpExecArray | null;
  while ((hit = re.exec(s))) {
    matched = true;
    const n = +hit[1];
    const u = hit[2] ?? "m";
    if (u.startsWith("h")) mins += n * 60;
    else if (u.startsWith("s")) mins += n / 60;
    else mins += n;
  }
  if (!matched) return null;
  const leftover = s.replace(re, "").trim();
  if (leftover) return null;
  return mins;
}

export function durationInRange(mins: number | null, min: number, max: number): mins is number {
  return mins != null && Number.isFinite(mins) && mins >= min && mins <= max;
}

export interface PatientField { blurred: boolean; error: string }

export const patientIdle = (): PatientField => ({ blurred: false, error: "" });

/** While typing: keep quiet until the first blur; once an error is showing, clear it as soon as the value is valid. */
export function patientInput(state: PatientField, valid: boolean): PatientField {
  if (state.error && valid) return { ...state, error: "" };
  return state;
}

/** Leaving the field: show the error only now. */
export function patientBlur(state: PatientField, valid: boolean, message: string): PatientField {
  return { blurred: true, error: valid ? "" : message };
}

export interface UndoSlot<T> { item: T; index: number; at: number }

export function undoPush<T>(item: T, index: number, now: number): UndoSlot<T> {
  return { item, index, at: now };
}

export function undoAlive<T>(slot: UndoSlot<T> | null, now: number, ms = UNDO_MS): boolean {
  return !!slot && now - slot.at < ms;
}

/** Put a deleted item back at its old index (clamped if the list shrank). */
export function undoRestore<T>(list: readonly T[], slot: UndoSlot<T>): T[] {
  const next = list.slice();
  const i = Math.max(0, Math.min(slot.index, next.length));
  next.splice(i, 0, slot.item);
  return next;
}

export function scrollFade(scrollTop: number, clientHeight: number, scrollHeight: number, fade = FADE_PX) {
  if (scrollHeight - clientHeight <= 1) return { top: 0, bottom: 0 };
  return {
    top: scrollTop > 1 ? fade : 0,
    bottom: scrollTop + clientHeight < scrollHeight - 1 ? fade : 0,
  };
}

export type SlideDir = "forward" | "back" | "none";

export function slideDir(from: number, to: number): SlideDir {
  if (from < 0 || to < 0 || from === to) return "none";
  return to > from ? "forward" : "back";
}

function nearest(value: number, edges: readonly number[], threshold: number): number {
  let best = value, dist = threshold + 1e-6;
  for (const e of edges) {
    const d = Math.abs(value - e);
    if (d <= threshold && d < dist) { dist = d; best = e; }
  }
  return best;
}

/** Snap a point to nearby x/y edges. Outside the threshold, coordinates stay unchanged. */
export function magneticSnapPoint(
  x: number, y: number,
  edges: { x?: readonly number[]; y?: readonly number[] },
  threshold = SNAP_PX,
): { x: number; y: number } {
  return {
    x: nearest(x, edges.x ?? [], threshold),
    y: nearest(y, edges.y ?? [], threshold),
  };
}

export interface SnapRect { x: number; y: number; w: number; h: number }

/** Snap a window so any of its edges docks to a screen or taskbar edge. */
export function magneticSnapRect(
  rect: SnapRect,
  screen: SnapRect,
  taskbars: readonly SnapRect[] = [],
  threshold = SNAP_PX,
): SnapRect {
  const xs = [screen.x, screen.x + screen.w];
  const ys = [screen.y, screen.y + screen.h];
  for (const t of taskbars) {
    xs.push(t.x, t.x + t.w);
    ys.push(t.y, t.y + t.h);
  }
  let { x, y } = rect;
  const left = nearest(x, xs, threshold);
  const right = nearest(x + rect.w, xs, threshold);
  if (left !== x) x = left;
  else if (right !== x + rect.w) x = right - rect.w;
  const top = nearest(y, ys, threshold);
  const bottom = nearest(y + rect.h, ys, threshold);
  if (top !== y) y = top;
  else if (bottom !== y + rect.h) y = bottom - rect.h;
  return { x, y, w: rect.w, h: rect.h };
}
