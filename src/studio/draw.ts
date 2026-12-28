// Paint a capture onto a canvas: background, optional window bar, rounded shot, shadow, redactions.
import { type Aspect, type Box, type Pad, type Radius, type Shadow, denormBox, layoutShot, radiusPx, shadowsFor } from "../services/capture.ts";
import { type Mark, paintMarks, unit } from "./marks.ts";
import { type BackdropId, type Rgb, type Trim, css, fieldOf, fillFor, luma } from "./backdrops.ts";

export type RedactStyle = "ink" | "pixel";

/** What the picture itself gives its background: its hues, a tiny copy for Blur, how light it is (0–1), and the colour of its top edge. */
export interface ShotLook { hues: [number, number] | null; tiny: HTMLCanvasElement; light: number; top: Rgb }

export interface DrawOpts {
  backdrop: BackdropId;
  /** "Your colour" */
  color: string;
  pad: Pad;
  radius: Radius;
  shadow: Shadow;
  aspect: Aspect;
  frame: boolean;
  redacts: { box: Box; on: boolean }[];
  redactStyle: RedactStyle;
  look: ShotLook | null;
  /** the picture behind it: your wallpaper, or one you chose */
  behind: HTMLImageElement | null;
  trim: Trim | null;
  /** arrows, words and the rest; `skip` is the one being typed */
  marks: Mark[];
  /** the picture is cut to a part of it: nothing may stick out */
  cropped: boolean;
  skip?: string;
  scale?: number;
}

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  const rr = Math.max(0, Math.min(r, w / 2, h / 2));
  ctx.beginPath();
  ctx.moveTo(x + rr, y);
  ctx.arcTo(x + w, y, x + w, y + h, rr);
  ctx.arcTo(x + w, y + h, x, y + h, rr);
  ctx.arcTo(x, y + h, x, y, rr);
  ctx.arcTo(x, y, x + w, y, rr);
  ctx.closePath();
}

const blank = (w: number, h: number) => Object.assign(document.createElement("canvas"), { width: w, height: h });

/** Fill the whole canvas with a picture, cutting what doesn't fit. */
function cover(ctx: CanvasRenderingContext2D, img: HTMLImageElement | HTMLCanvasElement, w: number, h: number) {
  const iw = img instanceof HTMLImageElement ? img.naturalWidth : img.width, ih = img instanceof HTMLImageElement ? img.naturalHeight : img.height;
  const k = Math.max(w / iw, h / ih);
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(img, (w - iw * k) / 2, (h - ih * k) / 2, iw * k, ih * k);
}

const fields = new Map<string, HTMLCanvasElement>();
/** A background is computed once, small, and enlarged. */
function field(id: BackdropId, hues: [number, number] | null): HTMLCanvasElement | null {
  const key = `${id}:${hues ?? ""}`, had = fields.get(key);
  if (had) return had;
  const fill = fillFor(id, hues);
  if (!fill) return null;
  const c = blank(160, 100);
  c.getContext("2d")!.putImageData(new ImageData(fieldOf(fill, 160, 100) as Uint8ClampedArray<ArrayBuffer>, 160, 100), 0, 0);
  if (fields.size > 60) fields.clear();
  fields.set(key, c);
  return c;
}

export function paintBackdrop(ctx: CanvasRenderingContext2D, o: Pick<DrawOpts, "backdrop" | "color" | "look" | "behind">, w: number, h: number) {
  ctx.clearRect(0, 0, w, h);
  if (o.backdrop === "clear") return;
  if (o.backdrop === "color") { ctx.fillStyle = o.color; ctx.fillRect(0, 0, w, h); return; }
  if ((o.backdrop === "wallpaper" || o.backdrop === "picture") && o.behind) return cover(ctx, o.behind, w, h);
  if (o.backdrop === "blur" && o.look) {
    // (from a copy far too small to read anything in, so a covered secret can't show through)
    const soft = blank(160, 100), s = soft.getContext("2d")!;
    // (a dark picture gets a lighter one behind it and a light one a darker, or its edges would vanish)
    s.filter = `blur(9px) saturate(1.8) brightness(${o.look.light < 0.35 ? 1.9 : o.look.light > 0.75 ? 0.86 : 1})`;
    s.imageSmoothingQuality = "high";
    s.drawImage(o.look.tiny, -30, -20, 220, 140);
    return cover(ctx, soft, w, h);
  }
  const f = field(o.backdrop, o.look?.hues ?? null) ?? field("glow", o.look?.hues ?? null)!;
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(f, 0, 0, w, h);
}

/** `k`: how much the canvas is scaled. Reading from it is in its own pixels, drawing on it isn't. */
function pixelate(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, k: number) {
  const sx = Math.max(1, Math.round(x));
  const sy = Math.max(1, Math.round(y));
  const sw = Math.max(1, Math.round(w));
  const sh = Math.max(1, Math.round(h));
  const cell = Math.max(6, Math.round(Math.min(sw, sh) / 4));
  const tw = Math.max(1, Math.round(sw / cell));
  const th = Math.max(1, Math.round(sh / cell));
  const tmp = blank(tw, th);
  const t = tmp.getContext("2d")!;
  t.imageSmoothingEnabled = false;
  t.drawImage(ctx.canvas, sx * k, sy * k, sw * k, sh * k, 0, 0, tw, th);
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(tmp, 0, 0, tw, th, sx, sy, sw, sh);
  ctx.imageSmoothingEnabled = true;
}

/** The marks, over a painted picture. On their own, so that dragging one doesn't paint everything again. */
export function drawMarks(ctx: CanvasRenderingContext2D, lay: ReturnType<typeof layoutShot>, opts: DrawOpts) {
  if (!opts.marks.length) return;
  const k = opts.scale ?? 1, { cardX: x, cardY: y, cardW: w, cardH: h, imgX, imgY } = lay;
  const card = (c: CanvasRenderingContext2D) => roundRect(c, x - imgX, y - imgY, w, h, radiusPx(opts.radius, w, h));
  ctx.save();
  ctx.setTransform(k, 0, 0, k, imgX * k, imgY * k);
  if (opts.cropped) { card(ctx); ctx.clip(); }
  paintMarks(ctx, opts.marks, { u: unit(lay.imgW, lay.imgH), dark: (opts.look?.light ?? 1) < 0.4, k, card, area: { x: x - imgX, y: y - imgY, w, h }, skip: opts.skip });
  ctx.restore();
}

export function drawStudio(canvas: HTMLCanvasElement, img: CanvasImageSource, imgW: number, imgH: number, opts: DrawOpts) {
  const scale = opts.scale ?? 1;
  const lay = layoutShot(imgW, imgH, opts.pad, opts.aspect, opts.frame, opts.trim);
  canvas.width = Math.round(lay.canvasW * scale);
  canvas.height = Math.round(lay.canvasH * scale);
  const ctx = canvas.getContext("2d")!;
  ctx.setTransform(scale, 0, 0, scale, 0, 0);
  paintBackdrop(ctx, opts, lay.canvasW, lay.canvasH);

  const { cardX: x0, cardY: y0, cardW: w, cardH: h } = lay;
  const r = radiusPx(opts.radius, w, h);

  const t = opts.trim, top = t?.color ?? opts.look?.top ?? [240, 238, 234];
  // (two shadows, as a real one has: a wide soft one, and a tight one where it touches)
  if (opts.backdrop !== "clear") for (const s of shadowsFor(opts.shadow, w, h)) {
    ctx.save();
    ctx.shadowColor = s.color;
    ctx.shadowBlur = s.blur * scale; // (the canvas's own scale doesn't reach shadows)
    ctx.shadowOffsetY = s.y * scale;
    ctx.fillStyle = css(top); // (its own colour, so nothing darker shows at the round corners)
    roundRect(ctx, x0, y0, w, h, r);
    ctx.fill();
    ctx.restore();
  }

  ctx.save();
  roundRect(ctx, x0, y0, w, h, r);
  ctx.clip();
  if (opts.frame) {
    ctx.fillStyle = css(top);
    ctx.fillRect(x0, y0, w, lay.frameH);
    ctx.fillStyle = luma(top) > 0.5 ? "rgba(0,0,0,.05)" : "rgba(255,255,255,.08)";
    ctx.fillRect(x0, y0, w, lay.frameH);
    const cy = y0 + lay.frameH / 2, d = lay.frameH * 0.17;
    ["#ec6a5e", "#f4bf4f", "#61c554"].forEach((c, i) => {
      ctx.beginPath();
      ctx.fillStyle = c;
      ctx.arc(x0 + lay.frameH * (0.5 + i * 0.56), cy, d, 0, Math.PI * 2);
      ctx.fill();
    });
  }
  if (t) {
    ctx.fillStyle = css(t.color);
    ctx.fillRect(x0, y0 + lay.frameH, w, h - lay.frameH);
    ctx.beginPath();
    ctx.rect(lay.imgX + t.l, lay.imgY + t.t, imgW - t.l - t.r, imgH - t.t - t.b);
    ctx.clip();
  }
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(img, lay.imgX, lay.imgY, lay.imgW, lay.imgH);

  for (const item of opts.redacts) {
    if (!item.on) continue;
    const b = denormBox(item.box, lay.imgW, lay.imgH);
    const x = lay.imgX + b.x;
    const y = lay.imgY + b.y;
    if (opts.redactStyle === "pixel") pixelate(ctx, x, y, b.w, b.h, scale);
    else {
      ctx.fillStyle = "#1d1a1a";
      ctx.fillRect(x, y, b.w, b.h);
    }
  }
  ctx.restore();

  if (r > 0) {
    ctx.save();
    ctx.strokeStyle = luma(top) > 0.5 ? "rgba(29,26,26,.1)" : "rgba(255,255,255,.1)";
    ctx.lineWidth = 1;
    roundRect(ctx, x0 + 0.5, y0 + 0.5, w - 1, h - 1, r);
    ctx.stroke();
    ctx.restore();
  }
  drawMarks(ctx, lay, opts);

  return lay;
}
