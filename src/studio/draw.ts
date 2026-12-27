// Paint a capture onto a canvas: backdrop, optional window chrome, rounded shot, shadow, redactions.
import {
  type Aspect, type BackdropId, type Box, type Pad, type Radius, type Shadow,
  denormBox, layoutShot, shadowSpec,
} from "../services/capture.ts";

export type RedactStyle = "ink" | "pixel";

export interface DrawOpts {
  backdrop: BackdropId;
  pad: Pad;
  radius: Radius;
  shadow: Shadow;
  aspect: Aspect;
  frame: boolean;
  redacts: { box: Box; on: boolean }[];
  redactStyle: RedactStyle;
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

function paintBackdrop(ctx: CanvasRenderingContext2D, id: BackdropId, w: number, h: number) {
  if (id === "clear") {
    ctx.clearRect(0, 0, w, h);
    return;
  }
  const g = ctx.createLinearGradient(0, 0, w, h);
  if (id === "paper") { g.addColorStop(0, "#f6efe4"); g.addColorStop(1, "#e7dccb"); }
  else if (id === "studio") { g.addColorStop(0, "#2c2b31"); g.addColorStop(1, "#1b1a1e"); }
  else if (id === "slate") { g.addColorStop(0, "#3d4148"); g.addColorStop(1, "#2a2d33"); }
  else if (id === "sunset") { g.addColorStop(0, "#f3dcc6"); g.addColorStop(0.55, "#e8c4a8"); g.addColorStop(1, "#d9b396"); }
  else if (id === "fog") { g.addColorStop(0, "#eceae6"); g.addColorStop(1, "#d8d5cf"); }
  else { g.addColorStop(0, "#f4eee6"); g.addColorStop(1, "#e4ddd2"); }
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, w, h);
  if (id === "mesh") {
    ctx.save();
    ctx.strokeStyle = "rgba(29,26,26,.06)";
    ctx.lineWidth = 1;
    const step = Math.max(18, Math.round(Math.min(w, h) / 18));
    for (let x = 0; x <= w; x += step) { ctx.beginPath(); ctx.moveTo(x + 0.5, 0); ctx.lineTo(x + 0.5, h); ctx.stroke(); }
    for (let y = 0; y <= h; y += step) { ctx.beginPath(); ctx.moveTo(0, y + 0.5); ctx.lineTo(w, y + 0.5); ctx.stroke(); }
    ctx.restore();
  }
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
  const tmp = document.createElement("canvas");
  tmp.width = tw;
  tmp.height = th;
  const t = tmp.getContext("2d")!;
  t.imageSmoothingEnabled = false;
  t.drawImage(ctx.canvas, sx * k, sy * k, sw * k, sh * k, 0, 0, tw, th);
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(tmp, 0, 0, tw, th, sx, sy, sw, sh);
  ctx.imageSmoothingEnabled = true;
}

export function drawStudio(canvas: HTMLCanvasElement, img: CanvasImageSource, imgW: number, imgH: number, opts: DrawOpts) {
  const scale = opts.scale ?? 1;
  const lay = layoutShot(imgW, imgH, opts.pad, opts.aspect, opts.frame);
  canvas.width = Math.round(lay.canvasW * scale);
  canvas.height = Math.round(lay.canvasH * scale);
  const ctx = canvas.getContext("2d")!;
  ctx.setTransform(scale, 0, 0, scale, 0, 0);
  paintBackdrop(ctx, opts.backdrop, lay.canvasW, lay.canvasH);

  const shotX = lay.imgX;
  const shotY = lay.imgY - lay.frameH;
  const shotW = lay.imgW;
  const shotH = lay.imgH + lay.frameH;
  const r = opts.radius;

  const sh = shadowSpec(opts.shadow);
  if (sh && opts.backdrop !== "clear") {
    ctx.save();
    ctx.shadowColor = sh.color;
    ctx.shadowBlur = sh.blur;
    ctx.shadowOffsetY = sh.y;
    ctx.fillStyle = "#111";
    roundRect(ctx, shotX, shotY, shotW, shotH, r);
    ctx.fill();
    ctx.restore();
  }

  ctx.save();
  roundRect(ctx, shotX, shotY, shotW, shotH, r);
  ctx.clip();
  if (opts.frame) {
    ctx.fillStyle = opts.backdrop === "studio" || opts.backdrop === "slate" ? "#2a292e" : "#efe8dc";
    ctx.fillRect(shotX, shotY, shotW, lay.frameH);
    const cy = shotY + lay.frameH / 2;
    const dots = ["#e06c6c", "#d4b15a", "#6aaa6a"];
    dots.forEach((c, i) => {
      ctx.beginPath();
      ctx.fillStyle = c;
      ctx.arc(shotX + 14 + i * 14, cy, 4.2, 0, Math.PI * 2);
      ctx.fill();
    });
  }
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
    ctx.strokeStyle = "rgba(29,26,26,.12)";
    ctx.lineWidth = 1;
    roundRect(ctx, shotX + 0.5, shotY + 0.5, shotW - 1, shotH - 1, r);
    ctx.stroke();
    ctx.restore();
  }

  return lay;
}
