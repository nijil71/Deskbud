// What goes behind a picture in Capture Studio, and how the plain space inside it is evened out.
// Colours are mixed in OKLab, where equal steps look equal: that's what keeps a blend of two hues from
// going grey in the middle. Nothing here touches the page, so npm test covers it.

export type BackdropId =
  | "glow" | "soft" | "deep" | "blur"
  | "peach" | "rose" | "lilac" | "sky" | "mint" | "dusk" | "night" | "forest"
  | "paper" | "white" | "ink" | "color"
  | "wallpaper" | "picture" | "clear";

export type Rgb = [number, number, number];
type Lab = [number, number, number];
/** lightness 0–1, strength 0–0.3, hue in degrees */
type Lch = [number, number, number];
/** A soft light: where it sits and how far it reaches (0–1 of the canvas), and its colour. */
interface Glow { x: number; y: number; r: number; c: Lch }
export type Fill = { base: Lch; glows: Glow[] };

export const BACKDROPS: { group: string; items: { id: BackdropId; label: string }[] }[] = [
  { group: "Matches your picture", items: [
    { id: "glow", label: "Glow" }, { id: "soft", label: "Soft" }, { id: "deep", label: "Deep" }, { id: "blur", label: "Blur" }] },
  { group: "Colours", items: [
    { id: "peach", label: "Peach" }, { id: "rose", label: "Rose" }, { id: "lilac", label: "Lilac" }, { id: "sky", label: "Sky" },
    { id: "mint", label: "Mint" }, { id: "dusk", label: "Dusk" }, { id: "night", label: "Night" }, { id: "forest", label: "Forest" }] },
  { group: "Plain", items: [
    { id: "paper", label: "Paper" }, { id: "white", label: "White" }, { id: "ink", label: "Ink" }, { id: "color", label: "Colour…" }] },
  { group: "Yours", items: [
    { id: "wallpaper", label: "Wallpaper" }, { id: "picture", label: "Picture…" }, { id: "clear", label: "None" }] },
];

// ---------------------------------------------------------------- colour

const lin = (v: number) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
const unlin = (v: number) => 255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * Math.max(0, v) ** (1 / 2.4) - 0.055);

export function toLab([r, g, b]: Rgb): Lab {
  const R = lin(r), G = lin(g), B = lin(b);
  const l = Math.cbrt(0.4122214708 * R + 0.5363325363 * G + 0.0514459929 * B);
  const m = Math.cbrt(0.2119034982 * R + 0.6806995451 * G + 0.1073969566 * B);
  const s = Math.cbrt(0.0883024619 * R + 0.2817188376 * G + 0.6299787005 * B);
  return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s];
}

export function toRgb([L, a, b]: Lab): Rgb {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3, m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3, s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s, -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s]
    .map((v) => Math.max(0, Math.min(255, unlin(v)))) as Rgb;
}

const lab = ([L, C, h]: Lch): Lab => [L, C * Math.cos((h * Math.PI) / 180), C * Math.sin((h * Math.PI) / 180)];
const turn = (h: number) => ((h % 360) + 360) % 360;
/** how far apart two hues are, 0–180 */
const apart = (a: number, b: number) => Math.abs(((a - b + 540) % 360) - 180);

export const css = (c: Rgb) => `rgb(${c.map(Math.round).join(",")})`;
export const luma = ([r, g, b]: Rgb) => (0.299 * r + 0.587 * g + 0.114 * b) / 255;

/** The two hues that stand out in a picture (RGBA pixels). A grey one has none: null.
 *  Read from the picture itself, not a small copy: that would wash out the colour of thin text. */
export function huesOf(px: Uint8ClampedArray): [number, number] | null {
  const bins = new Array<number>(36).fill(0);
  let n = 0, coloured = 0;
  const step = 4 * Math.max(1, Math.floor(px.length / 4 / 90_000) | 1); // (about 90,000 of them are plenty)
  for (let i = 0; i < px.length; i += step) {
    if (px[i + 3] < 128) continue;
    n++;
    const [L, a, b] = toLab([px[i], px[i + 1], px[i + 2]]), C = Math.hypot(a, b);
    if (C < 0.045 || L < 0.2 || L > 0.97) continue;
    coloured++;
    bins[Math.floor(turn((Math.atan2(b, a) * 180) / Math.PI) / 10) % 36] += C;
  }
  if (!n || coloured / n < 0.004) return null;
  // (a hue on the line between two bins counts for both)
  const sum = bins.map((v, i) => v + 0.6 * (bins[(i + 35) % 36] + bins[(i + 1) % 36]));
  const top = sum.indexOf(Math.max(...sum)), first = top * 10 + 5;
  let second = -1;
  sum.forEach((v, i) => { if (apart(i * 10 + 5, first) > 40 && v > sum[top] * 0.12 && (second < 0 || v > sum[second])) second = i; });
  return [first, second < 0 ? turn(first + 45) : second * 10 + 5];
}

// ---------------------------------------------------------------- the backgrounds

const four = (base: Lch, a: Lch, b: Lch, c: Lch, d: Lch): Fill => ({ base, glows: [
  { x: 0.05, y: 0.05, r: 0.62, c: a }, { x: 0.98, y: 0.12, r: 0.55, c: b }, { x: 0.86, y: 1, r: 0.6, c }, { x: 0.08, y: 0.95, r: 0.52, c: d }] });

const FILLS: Partial<Record<BackdropId, Fill>> = {
  peach: four([0.9, 0.05, 65], [0.92, 0.07, 80], [0.8, 0.13, 45], [0.74, 0.15, 28], [0.9, 0.06, 55]),
  rose: four([0.88, 0.06, 5], [0.93, 0.04, 20], [0.8, 0.12, 350], [0.71, 0.16, 8], [0.86, 0.08, 330]),
  lilac: four([0.86, 0.06, 300], [0.93, 0.04, 330], [0.77, 0.12, 305], [0.7, 0.13, 285], [0.87, 0.07, 345]),
  sky: four([0.88, 0.06, 235], [0.95, 0.03, 210], [0.8, 0.11, 230], [0.7, 0.14, 255], [0.89, 0.07, 200]),
  mint: four([0.9, 0.06, 170], [0.95, 0.05, 140], [0.84, 0.1, 165], [0.76, 0.11, 195], [0.92, 0.07, 120]),
  dusk: four([0.45, 0.11, 340], [0.32, 0.1, 290], [0.5, 0.15, 350], [0.75, 0.15, 50], [0.42, 0.13, 310]),
  night: four([0.24, 0.05, 265], [0.38, 0.12, 265], [0.2, 0.04, 280], [0.42, 0.09, 215], [0.19, 0.04, 260]),
  forest: four([0.3, 0.05, 165], [0.45, 0.09, 150], [0.26, 0.04, 185], [0.5, 0.09, 175], [0.23, 0.04, 160]),
  paper: { base: [0.95, 0.018, 80], glows: [{ x: 1, y: 1, r: 0.9, c: [0.9, 0.03, 75] }] },
  white: { base: [1, 0, 0], glows: [] },
  ink: { base: [0.24, 0.008, 60], glows: [{ x: 0.2, y: 0, r: 0.8, c: [0.31, 0.01, 60] }] },
};

/** The look for this background. `hues`: what `huesOf` found; a grey picture gets a warm, quiet one. */
export function fillFor(id: BackdropId, hues: [number, number] | null): Fill | null {
  const [a, second] = hues ?? [60, 30], k = hues ? 1 : 0.6;
  // (opposite colours side by side shout: the second keeps to its own side, but comes nearer)
  const way = ((second - a + 540) % 360) - 180, b = turn(a + Math.sign(way) * Math.min(90, Math.abs(way)));
  if (id === "glow") return four([0.88, 0.06 * k, a], [0.93, 0.05 * k, turn(a + 20)], [0.79, 0.13 * k, a], [0.72, 0.14 * k, b], [0.88, 0.08 * k, turn(b - 15)]);
  if (id === "soft") return four([0.955, 0.018 * k, a], [0.97, 0.014 * k, a], [0.93, 0.035 * k, a], [0.91, 0.04 * k, b], [0.96, 0.02 * k, b]);
  if (id === "deep" && !hues) return four([0.29, 0.02, 260], [0.4, 0.035, 250], [0.25, 0.02, 280], [0.43, 0.04, 265], [0.23, 0.015, 260]);
  if (id === "deep") return four([0.27, 0.05 * k, a], [0.38, 0.09 * k, a], [0.23, 0.04 * k, turn(a + 20)], [0.42, 0.1 * k, b], [0.21, 0.035 * k, a]);
  return FILLS[id] ?? null;
}

/** RGBA pixels of a fill, w × h. It's all soft, so a small one enlarged looks the same. */
export function fieldOf(fill: Fill, w: number, h: number): Uint8ClampedArray {
  const out = new Uint8ClampedArray(w * h * 4), base = lab(fill.base), glows = fill.glows.map((g) => ({ ...g, c: lab(g.c) }));
  for (let y = 0, o = 0; y < h; y++) for (let x = 0; x < w; x++, o += 4) {
    let W = 0.35, L = base[0] * W, A = base[1] * W, B = base[2] * W;
    for (const g of glows) {
      const d = ((x + 0.5) / w - g.x) ** 2 + ((y + 0.5) / h - g.y) ** 2, v = Math.exp(-d / (g.r * g.r * 0.5));
      W += v; L += g.c[0] * v; A += g.c[1] * v; B += g.c[2] * v;
    }
    const c = toRgb([L / W, A / W, B / W]);
    out[o] = c[0]; out[o + 1] = c[1]; out[o + 2] = c[2]; out[o + 3] = 255;
  }
  return out;
}

// ---------------------------------------------------------------- even edges

/** Plain space to cut from each side of a picture, and the even space (`m`, in the same `color`) that replaces it. */
export interface Trim { l: number; t: number; r: number; b: number; m: number; color: Rgb }

/** Is there plain, uneven space around what's in the picture? Only pixels that are all that one colour are ever cut,
 *  so nothing in it is lost. Null when something reaches an edge (a window, a photo) or it's even already. */
export function evenTrim(px: Uint8ClampedArray, w: number, h: number): Trim | null {
  if (w < 24 || h < 24) return null;
  const color: Rgb = [px[0], px[1], px[2]];
  const plain = (x: number, y: number) => {
    const i = (y * w + x) * 4;
    return Math.abs(px[i] - color[0]) < 7 && Math.abs(px[i + 1] - color[1]) < 7 && Math.abs(px[i + 2] - color[2]) < 7;
  };
  const row = (y: number, x0: number, x1: number) => { for (let x = x0; x < x1; x++) if (!plain(x, y)) return false; return true; };
  const col = (x: number, y0: number, y1: number) => { for (let y = y0; y < y1; y++) if (!plain(x, y)) return false; return true; };
  if (!row(0, 0, w) || !row(h - 1, 0, w) || !col(0, 0, h) || !col(w - 1, 0, h)) return null;
  let t = 0, b = 0, l = 0, r = 0;
  while (t < h && row(t, 0, w)) t++;
  if (t === h) return null; // (nothing but the one colour)
  while (row(h - 1 - b, 0, w)) b++;
  while (col(l, t, h - b)) l++;
  while (col(w - 1 - r, t, h - b)) r++;
  const mean = (w - l - r + h - t - b) / 2, m = Math.round(Math.max(12, Math.min(mean * 0.09, Math.max(mean * 0.045, Math.min(l, t, r, b)))));
  return Math.max(l, t, r, b) - Math.min(l, t, r, b) <= Math.max(6, mean * 0.03) ? null : { l, t, r, b, m, color };
}
