// What you put on a picture: arrows, boxes, a pen, a highlighter, text, numbers, a spotlight. Each one stays a thing
// you can pick up again, in the picture's own pixels. Shapes and geometry here are pure; painting takes a canvas.
import { luma } from "./backdrops.ts";

export type MarkTool = "arrow" | "box" | "pen" | "hi" | "text" | "num" | "spot";
export type Size = 1 | 2 | 3;
/** x, y, w, h: where it is. An arrow runs from its corner to x+w, y+h, so there w and h can be negative. */
export interface Mark { id: string; t: MarkTool | "cover"; x: number; y: number; w: number; h: number; color: string; size: Size; pts?: number[]; text?: string }

export const COLORS: { id: string; name: string }[] = [
  { id: "#e5383b", name: "Red" }, { id: "#ffb800", name: "Yellow" }, { id: "#1fa35c", name: "Green" },
  { id: "#2a6df4", name: "Blue" }, { id: "#1d1a1a", name: "Black" }, { id: "#ffffff", name: "White" },
];

const rgb = (hex: string): [number, number, number] => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as [number, number, number];
/** A highlighter's ink is lighter, so the words under it stay easy to read. */
const HI: Record<string, string> = { "#e5383b": "#ffb3ad", "#ffb800": "#ffe352", "#1fa35c": "#a4efb8", "#2a6df4": "#a9d2ff", "#1d1a1a": "#cfcbc5" };
/** Black or white, whichever reads on this colour. */
export const inkOn = (hex: string) => (luma(rgb(hex)) > 0.62 ? "#1d1a1a" : "#ffffff");

/** One step of size for a picture this big: marks look the same on a small snip and a whole screen. */
export const unit = (w: number, h: number) => Math.max(1, Math.min(3.2, (w + h) / 1500));
export const strokeOf = (m: Mark, u: number) => [2.6, 4.2, 7][m.size - 1] * u * (m.t === "arrow" ? 1.35 : 1);
export const fontOf = (m: Mark, u: number) => [16, 24, 36][m.size - 1] * u;
export const radiusOf = (m: Mark, u: number) => [11, 15, 21][m.size - 1] * u;

/** The upright box around it. */
export function boundsOf(m: Mark, u: number): { x: number; y: number; w: number; h: number } {
  if (m.t === "num") { const r = radiusOf(m, u); return { x: m.x - r, y: m.y - r, w: r * 2, h: r * 2 }; }
  return { x: Math.min(m.x, m.x + m.w), y: Math.min(m.y, m.y + m.h), w: Math.abs(m.w), h: Math.abs(m.h) };
}

/** How far a point is from the line between two others. */
export function distTo(px: number, py: number, x0: number, y0: number, x1: number, y1: number): number {
  const dx = x1 - x0, dy = y1 - y0, k = dx || dy ? Math.max(0, Math.min(1, ((px - x0) * dx + (py - y0) * dy) / (dx * dx + dy * dy))) : 0;
  return Math.hypot(px - x0 - k * dx, py - y0 - k * dy);
}

/** Is this point on it? `inside`: anywhere in it, for a click. Without: only what you'd see of it, so that a drag that
 *  starts inside a box, a highlight or a spotlight draws something new there. */
export function hit(m: Mark, x: number, y: number, u: number, near: number, inside: boolean): boolean {
  const b = boundsOf(m, u), pad = near + (m.t === "arrow" || m.t === "pen" || m.t === "box" ? strokeOf(m, u) / 2 : 0);
  if (m.t === "arrow") return distTo(x, y, m.x, m.y, m.x + m.w, m.y + m.h) <= pad + strokeOf(m, u);
  if (m.t === "pen") {
    const p = m.pts ?? [];
    for (let i = 0; i + 3 < p.length; i += 2) if (distTo(x, y, p[i], p[i + 1], p[i + 2], p[i + 3]) <= pad) return true;
    return p.length === 2 && Math.hypot(x - p[0], y - p[1]) <= pad;
  }
  const outer = x >= b.x - pad && x <= b.x + b.w + pad && y >= b.y - pad && y <= b.y + b.h + pad;
  if (inside || m.t === "text" || m.t === "num") return outer;
  return outer && !(x > b.x + pad && x < b.x + b.w - pad && y > b.y + pad && y < b.y + b.h - pad);
}

export function moved(m: Mark, dx: number, dy: number): Mark {
  return { ...m, x: m.x + dx, y: m.y + dy, pts: m.pts?.map((v, i) => v + (i % 2 ? dy : dx)) };
}

export type Grip = "a" | "b" | "nw" | "ne" | "sw" | "se";
export function gripsOf(m: Mark, u: number): { g: Grip; x: number; y: number }[] {
  if (m.t === "arrow") return [{ g: "a", x: m.x, y: m.y }, { g: "b", x: m.x + m.w, y: m.y + m.h }];
  if (m.t === "pen" || m.t === "text" || m.t === "num") return [];
  const b = boundsOf(m, u);
  return [{ g: "nw", x: b.x, y: b.y }, { g: "ne", x: b.x + b.w, y: b.y }, { g: "sw", x: b.x, y: b.y + b.h }, { g: "se", x: b.x + b.w, y: b.y + b.h }];
}

/** Pull one of its grips to a point. A box pulled past its other side turns over. */
export function pulled(m: Mark, g: Grip, x: number, y: number): Mark {
  if (g === "a") return { ...m, x, y, w: m.x + m.w - x, h: m.y + m.h - y };
  if (g === "b") return { ...m, w: x - m.x, h: y - m.y };
  const ox = g === "nw" || g === "sw" ? m.x + m.w : m.x, oy = g === "nw" || g === "ne" ? m.y + m.h : m.y;
  return { ...m, x: Math.min(x, ox), y: Math.min(y, oy), w: Math.abs(x - ox), h: Math.abs(y - oy) };
}

/** Shift while you draw: a square, or an arrow in steps of 45°. */
export function straight(t: Mark["t"], w: number, h: number): { w: number; h: number } {
  if (t !== "arrow") { const s = Math.max(Math.abs(w), Math.abs(h)); return { w: s * (w < 0 ? -1 : 1), h: s * (h < 0 ? -1 : 1) }; }
  const len = Math.hypot(w, h), a = Math.round(Math.atan2(h, w) / (Math.PI / 4)) * (Math.PI / 4);
  return { w: Math.cos(a) * len, h: Math.sin(a) * len };
}

/** The number a step shows: they count themselves, so taking one away closes the gap. */
export const stepOf = (marks: Mark[], m: Mark) => marks.filter((x) => x.t === "num").findIndex((x) => x.id === m.id) + 1;

export const FONT = `"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif`;
const LINE = 1.25;
/** Give a text its size on the picture. */
export function fitText(ctx: CanvasRenderingContext2D, m: Mark, u: number): Mark {
  const f = fontOf(m, u), lines = (m.text ?? "").split("\n");
  ctx.save();
  ctx.font = `700 ${f}px ${FONT}`;
  const w = Math.max(...lines.map((l) => ctx.measureText(l).width));
  ctx.restore();
  return { ...m, w, h: lines.length * f * LINE };
}

type R = { x: number; y: number; w: number; h: number };
/** Paint them. The canvas is already moved so that 0,0 is the picture's corner; `card` is the picture's own shape. */
export function paintMarks(ctx: CanvasRenderingContext2D, marks: Mark[], o: { u: number; dark: boolean; k: number; card: (c: CanvasRenderingContext2D) => void; area: R; skip?: string }) {
  const { u } = o, seen = marks.filter((m) => m.id !== o.skip);
  const flat = seen.filter((m) => m.t === "hi"), spots = seen.filter((m) => m.t === "spot");
  if (flat.length || spots.length) {
    ctx.save();
    o.card(ctx);
    ctx.clip();
    for (const m of flat) {
      const b = boundsOf(m, u);
      ctx.save();
      // (as a real one works on paper; on a dark picture that would show nothing)
      if (o.dark) ctx.globalAlpha = 0.38; else ctx.globalCompositeOperation = "multiply";
      ctx.fillStyle = HI[m.color] ?? m.color;
      ctx.beginPath(); ctx.roundRect(b.x, b.y, b.w, b.h, 3 * u); ctx.fill();
      ctx.restore();
    }
    if (spots.length) {
      // everything but the spotlights gets dark: one shape with holes, so two that overlap stay bright
      const c = Object.assign(document.createElement("canvas"), { width: Math.max(1, Math.ceil(o.area.w * o.k)), height: Math.max(1, Math.ceil(o.area.h * o.k)) }), x = c.getContext("2d")!;
      x.scale(o.k, o.k); x.translate(-o.area.x, -o.area.y);
      x.fillStyle = "rgba(12,10,12,.58)"; x.fillRect(o.area.x, o.area.y, o.area.w, o.area.h);
      x.globalCompositeOperation = "destination-out"; x.fillStyle = "#000";
      for (const m of spots) { const b = boundsOf(m, u); x.beginPath(); x.roundRect(b.x, b.y, b.w, b.h, 8 * u); x.fill(); }
      ctx.drawImage(c, o.area.x, o.area.y, o.area.w, o.area.h);
    }
    ctx.restore();
  }
  for (const m of seen) {
    if (m.t === "hi" || m.t === "spot" || m.t === "cover") continue;
    const s = strokeOf(m, u);
    ctx.save();
    ctx.lineCap = ctx.lineJoin = "round";
    ctx.strokeStyle = ctx.fillStyle = m.color;
    // (a little shadow lifts it off whatever is under it, its own colour too)
    ctx.shadowColor = "rgba(0,0,0,.38)"; ctx.shadowBlur = 5 * u * o.k; ctx.shadowOffsetY = 1.2 * u * o.k;
    if (m.t === "arrow") {
      const len = Math.hypot(m.w, m.h), a = Math.atan2(m.h, m.w), head = Math.min(len * 0.6, s * 3.6 + 5 * u), half = head * 0.52, thin = s * 0.28, thick = s * 0.6, neck = len - head * 0.82;
      ctx.translate(m.x, m.y); ctx.rotate(a);
      // one shape: it widens toward the head
      ctx.beginPath();
      ctx.moveTo(0, -thin); ctx.lineTo(neck, -thick); ctx.lineTo(len - head, -half); ctx.lineTo(len, 0); ctx.lineTo(len - head, half); ctx.lineTo(neck, thick); ctx.lineTo(0, thin);
      ctx.arc(0, 0, thin, Math.PI / 2, -Math.PI / 2);
      ctx.closePath(); ctx.fill();
      ctx.shadowColor = "transparent"; ctx.lineWidth = s * 0.3; ctx.stroke(); // (rounds its corners)
    } else if (m.t === "box") {
      const b = boundsOf(m, u);
      ctx.lineWidth = s;
      ctx.beginPath(); ctx.roundRect(b.x, b.y, b.w, b.h, Math.min(5 * u, b.w / 2, b.h / 2)); ctx.stroke();
    } else if (m.t === "pen") {
      const p = m.pts ?? [];
      ctx.lineWidth = s;
      ctx.beginPath(); ctx.moveTo(p[0], p[1]);
      for (let i = 2; i + 3 < p.length; i += 2) ctx.quadraticCurveTo(p[i], p[i + 1], (p[i] + p[i + 2]) / 2, (p[i + 1] + p[i + 3]) / 2);
      ctx.lineTo(p[p.length - 2], p[p.length - 1]);
      ctx.stroke();
    } else if (m.t === "num") {
      const r = radiusOf(m, u), n = String(stepOf(marks, m));
      ctx.beginPath(); ctx.arc(m.x, m.y, r, 0, Math.PI * 2); ctx.fill();
      ctx.shadowColor = "transparent";
      ctx.lineWidth = 1.6 * u; ctx.strokeStyle = inkOn(m.color) === "#ffffff" ? "#ffffff" : "rgba(29,26,26,.7)"; ctx.stroke();
      ctx.fillStyle = inkOn(m.color); ctx.font = `700 ${r * (n.length > 1 ? 1 : 1.2)}px ${FONT}`; ctx.textAlign = "center"; ctx.textBaseline = "alphabetic";
      const t = ctx.measureText(n);
      ctx.fillText(n, m.x, m.y + (t.actualBoundingBoxAscent - t.actualBoundingBoxDescent) / 2);
    } else {
      const f = fontOf(m, u);
      ctx.font = `700 ${f}px ${FONT}`; ctx.textBaseline = "alphabetic";
      // (each line where a text box puts it, so nothing moves when you finish typing)
      const t = ctx.measureText("x"), up = t.fontBoundingBoxAscent, line = (i: number) => m.y + i * f * LINE + (f * LINE - up - t.fontBoundingBoxDescent) / 2 + up;
      ctx.lineWidth = f * 0.2; ctx.strokeStyle = inkOn(m.color);
      const lines = (m.text ?? "").split("\n");
      lines.forEach((l, i) => ctx.strokeText(l, m.x, line(i)));
      ctx.shadowColor = "transparent";
      lines.forEach((l, i) => ctx.fillText(l, m.x, line(i)));
    }
    ctx.restore();
  }
}

/** The words in a picture, line by line: only what you can still see (not covered, not cut away). */
export function visibleText(lines: { text: string; words: { text: string; x: number; y: number; w: number; h: number }[] }[], covers: R[], crop: R | null): string {
  const over = (a: R, b: R) => Math.max(0, Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x)) * Math.max(0, Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y));
  return lines.map((l) => {
    const left = l.words.filter((w) => !covers.some((c) => over(w, c) > 0) && (!crop || over(w, crop) > 0.5 * w.w * w.h));
    return left.length === l.words.length ? l.text : left.map((w) => w.text).join(/\s/.test(l.text) ? " " : "");
  }).filter(Boolean).join("\n");
}
