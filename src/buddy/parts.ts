// Hand-drawn part presets for the built-in rig. Geometry stays in head-local
// coordinates (face centre = 0,0) so the existing deformer, hair lag and boil still apply.

import { roundRectPts, type Pt } from "./shapes.ts";
import type { Extra, GlassesStyle, HairStyle, Outfit } from "../shared/look.ts";

export interface Tuft {
  at: [number, number];
  pts: Pt[];
}

export interface HairParts {
  hair: Pt[];
  tufts: Tuft[];
  shine: [number, number, number, number][];
  /** 0 = no hair lag (bald), 1 = default, >1 = longer hair. */
  lag: number;
}

const HAIR_DEFAULT: Pt[] = [
  [-66, 20, 1], [-62, -8], [-82, -22, 1], [-66, -36], [-78, -60, 1], [-52, -70], [-30, -86], [-8, -92],
  [14, -94], [36, -90], [58, -84], [90, -84, 1], [72, -62], [86, -40, 1], [68, -30], [66, 18, 1],
  [56, -4], [52, -20], [42, -16, 1], [32, -34], [18, -30, 1], [8, -40], [-12, -38], [-26, -40],
  [-30, -16, 1], [-40, -36], [-48, -22], [-54, 4],
];
const TUFTS_DEFAULT: Tuft[] = [
  { at: [-40, -76], pts: [[-22, 14], [-14, -6], [-12, -34, 1], [6, -10], [20, 12]] },
  { at: [6, -86], pts: [[-24, 16], [-12, -10], [4, -44, 1], [14, -12], [26, 14]] },
  { at: [46, -80], pts: [[-22, 14], [-6, -8], [20, -36, 1], [18, -8], [24, 16]] },
];
const SHINE_DEFAULT: [number, number, number, number][] = [
  [-38, -58, -32, -68], [-10, -70, -4, -80], [22, -66, 28, -76], [44, -60, 48, -68],
  [-50, -38, -46, -46], [12, -48, 16, -54], [60, -48, 63, -54], [-22, -54, -19, -60],
];

const HAIR_SPIKY: Pt[] = [
  [-64, 16, 1], [-70, -10], [-88, -28, 1], [-62, -34], [-92, -62, 1], [-58, -68], [-70, -96, 1],
  [-28, -78], [-18, -108, 1], [8, -86], [22, -112, 1], [40, -82], [68, -104, 1], [62, -70],
  [92, -78, 1], [70, -48], [88, -28, 1], [64, -18], [70, 14, 1], [54, -6], [48, -22],
  [36, -14, 1], [22, -36], [8, -28, 1], [-6, -42], [-24, -30], [-36, -38], [-42, -14, 1],
  [-52, -32], [-58, 2],
];
const TUFTS_SPIKY: Tuft[] = [
  { at: [-38, -78], pts: [[-18, 12], [-22, -8], [-28, -42, 1], [4, -16], [18, 12]] },
  { at: [4, -90], pts: [[-20, 14], [-8, -16], [2, -52, 1], [16, -14], [22, 14]] },
  { at: [44, -82], pts: [[-16, 12], [-4, -10], [24, -46, 1], [20, -6], [22, 14]] },
];

const HAIR_LONG: Pt[] = [
  [-72, 62, 1], [-78, 22], [-90, -4], [-80, -34], [-86, -64, 1], [-54, -76], [-28, -92],
  [0, -98], [28, -94], [56, -86], [88, -78, 1], [76, -48], [90, -18, 1], [80, 16],
  [76, 62, 1], [60, 28], [54, -6], [42, -18, 1], [28, -34], [10, -32, 1], [-8, -40],
  [-26, -36], [-34, -14, 1], [-46, -32], [-58, -6], [-66, 28],
];
const TUFTS_LONG: Tuft[] = [
  { at: [-36, -78], pts: [[-16, 12], [-10, -4], [-6, -22, 1], [8, -6], [16, 12]] },
  { at: [8, -88], pts: [[-16, 12], [-8, -8], [2, -26, 1], [12, -8], [18, 12]] },
  { at: [42, -80], pts: [[-14, 12], [-6, -4], [10, -22, 1], [14, -4], [16, 12]] },
];
const SHINE_LONG: [number, number, number, number][] = [
  [-40, -56, -34, -68], [-8, -72, -2, -82], [24, -66, 30, -76],
  [-58, -8, -54, 10], [60, -6, 64, 12], [-22, -50, -18, -58],
];

const HAIR_CURLY: Pt[] = [
  [-62, 18], [-78, 4], [-88, -16], [-80, -34], [-92, -50], [-74, -62], [-80, -80],
  [-54, -78], [-48, -96], [-22, -88], [-8, -104], [16, -92], [34, -106], [52, -86],
  [74, -92], [78, -70], [94, -56], [80, -38], [90, -18], [74, -2], [70, 18],
  [54, -2], [46, -20], [32, -14, 1], [18, -32], [2, -28, 1], [-14, -36], [-30, -28],
  [-36, -10, 1], [-48, -26], [-54, 2],
];
const TUFTS_CURLY: Tuft[] = [
  { at: [-34, -80], pts: [[-18, 10], [-20, -8], [-8, -28], [10, -16], [16, 8], [0, 14]] },
  { at: [8, -90], pts: [[-16, 10], [-14, -12], [2, -30], [18, -12], [16, 10]] },
  { at: [40, -78], pts: [[-14, 10], [-8, -10], [12, -26], [20, -6], [12, 12]] },
];

const HAIR_SHORT: Pt[] = [
  [-58, 8], [-62, -10], [-70, -28], [-60, -46], [-48, -60], [-24, -70], [0, -74],
  [26, -70], [50, -60], [64, -44], [70, -24], [62, -6], [56, 8],
  [46, -8], [36, -18, 1], [20, -22], [4, -26], [-12, -24], [-28, -20], [-40, -12], [-50, 0],
];
const SHINE_SHORT: [number, number, number, number][] = [
  [-28, -48, -22, -56], [4, -56, 10, -64], [32, -46, 38, -54],
];

const EMPTY_TUFT: Tuft = { at: [0, -80], pts: [[0, 0], [0, 0], [0, 0]] };

export function hairParts(style: HairStyle): HairParts {
  if (style === "spiky") return { hair: HAIR_SPIKY, tufts: TUFTS_SPIKY, shine: SHINE_DEFAULT, lag: 1.15 };
  if (style === "long") return { hair: HAIR_LONG, tufts: TUFTS_LONG, shine: SHINE_LONG, lag: 1.35 };
  if (style === "curly") return { hair: HAIR_CURLY, tufts: TUFTS_CURLY, shine: SHINE_DEFAULT, lag: 1.05 };
  if (style === "short") return { hair: HAIR_SHORT, tufts: [EMPTY_TUFT, EMPTY_TUFT, EMPTY_TUFT], shine: SHINE_SHORT, lag: 0.35 };
  if (style === "bald") return { hair: [], tufts: [EMPTY_TUFT, EMPTY_TUFT, EMPTY_TUFT], shine: [], lag: 0 };
  return { hair: HAIR_DEFAULT, tufts: TUFTS_DEFAULT, shine: SHINE_DEFAULT, lag: 1 };
}

export interface GlassesParts {
  lenses: Pt[][];
  extras: Pt[][];
  filled: boolean;
  hidden: boolean;
}

const LENS_L = -28, LENS_R = 28, LENS_Y = 4;

export function glassesParts(style: GlassesStyle): GlassesParts {
  if (style === "none") return { lenses: [], extras: [], filled: false, hidden: true };
  if (style === "square") {
    return {
      lenses: [roundRectPts(LENS_L, LENS_Y, 50, 38, 5), roundRectPts(LENS_R, LENS_Y, 50, 38, 5)],
      extras: [
        [[-2, LENS_Y - 4], [0, LENS_Y - 7], [2, LENS_Y - 4]],
        [[-53, LENS_Y - 6], [-58, LENS_Y - 5], [-62, LENS_Y - 4]],
        [[53, LENS_Y - 6], [58, LENS_Y - 5], [62, LENS_Y - 4]],
      ],
      filled: false,
      hidden: false,
    };
  }
  if (style === "shades") {
    return {
      lenses: [roundRectPts(LENS_L, LENS_Y, 54, 36, 10), roundRectPts(LENS_R, LENS_Y, 54, 36, 10)],
      extras: [
        [[-3, LENS_Y - 2], [0, LENS_Y - 5], [3, LENS_Y - 2]],
        [[-55, LENS_Y - 4], [-60, LENS_Y - 3], [-63, LENS_Y - 2]],
        [[55, LENS_Y - 4], [60, LENS_Y - 3], [63, LENS_Y - 2]],
      ],
      filled: true,
      hidden: false,
    };
  }
  return {
    lenses: [roundRectPts(LENS_L, LENS_Y, 52, 40, 15), roundRectPts(LENS_R, LENS_Y, 52, 40, 15)],
    extras: [
      [[-2, LENS_Y - 6], [0, LENS_Y - 9], [2, LENS_Y - 6]],
      [[-54, LENS_Y - 8], [-58, LENS_Y - 7], [-62, LENS_Y - 6]],
      [[54, LENS_Y - 8], [58, LENS_Y - 7], [62, LENS_Y - 6]],
    ],
    filled: false,
    hidden: false,
  };
}

export function outfitPts(outfit: Outfit): Pt[] {
  if (outfit === "hoodie") {
    return [[-20, -46], [20, -46], [26, -22], [28, 0], [0, 4], [-28, 0], [-26, -22]];
  }
  if (outfit === "collar") {
    return [[-15, -40], [15, -40], [20, -20], [23, -1], [0, 2], [-23, -1], [-20, -20]];
  }
  if (outfit === "sweater") {
    return [[-17, -42], [17, -42], [22, -20], [24, -1], [0, 2], [-24, -1], [-22, -20]];
  }
  return [[-15, -42], [15, -42], [20, -20], [23, -1], [0, 2], [-23, -1], [-20, -20]];
}

export function outfitDetail(outfit: Outfit): string {
  if (outfit === "hoodie") {
    return `<path d="M-18 -42 Q-22 -58 0 -62 Q22 -58 18 -42" class="shirt"/><path d="M-16 -40 Q0 -26 16 -40" class="ln thin"/><path d="M-8 -36 Q0 -28 8 -36" class="ln thin"/><path d="M0 -30 v18" class="ln thin"/><path d="M-4 -14 h8" class="ln thin"/>`;
  }
  if (outfit === "collar") {
    return `<path d="M-10 -40 L0 -30 L10 -40" class="ln thin"/><path d="M0 -30 v10" class="ln thin"/>`;
  }
  if (outfit === "sweater") {
    return `<path d="M-12 -40 Q0 -34 12 -40" class="ln thin"/><path d="M-18 -18 H18" class="ln thin"/><path d="M-16 -10 H16" class="ln thin"/>`;
  }
  return `<path d="M-7 -40 Q0 -33 7 -40" class="ln thin"/>`;
}

/** Extra drawn in face space, sitting with the hats so a cap still fits. */
export function extraMarkup(extra: Extra): string {
  if (extra === "cat") {
    return `<g class="look-extra"><path d="M-42 -58 L-68 -112 L-18 -78 Z" class="hair" stroke="var(--ink)" stroke-width="3.4" stroke-linejoin="round"/><path d="M42 -58 L68 -112 L18 -78 Z" class="hair" stroke="var(--ink)" stroke-width="3.4" stroke-linejoin="round"/><path d="M-44 -66 L-60 -100 L-26 -78 Z" fill="var(--blush)" opacity=".85"/><path d="M44 -66 L60 -100 L26 -78 Z" fill="var(--blush)" opacity=".85"/></g>`;
  }
  if (extra === "antennae") {
    return `<g class="look-extra"><path d="M-16 -86 Q-22 -112 -10 -124" class="ln"/><path d="M16 -86 Q22 -112 10 -124" class="ln"/><circle cx="-10" cy="-126" r="5" class="ink-f"/><circle cx="10" cy="-126" r="5" class="ink-f"/></g>`;
  }
  if (extra === "headphones") {
    return `<g class="look-extra"><path d="M-58 -8 Q-62 -78 0 -86 Q62 -78 58 -8" class="ln"/><rect x="-70" y="-18" width="16" height="28" rx="6" class="shirt"/><rect x="54" y="-18" width="16" height="28" rx="6" class="shirt"/></g>`;
  }
  if (extra === "halo") {
    return `<g class="look-extra"><ellipse cx="0" cy="-108" rx="28" ry="8" fill="none" stroke="var(--accent)" stroke-width="4"/></g>`;
  }
  return "";
}

/** Compact signature so tests can tell parts apart without a DOM. */
export function partSignature(kind: "hair" | "glasses" | "outfit" | "extra", id: string): string {
  if (kind === "hair") {
    const p = hairParts(id as HairStyle);
    return `${id}:${p.hair.length}:${p.tufts[0].pts.length}:${p.lag}:${p.shine.length}`;
  }
  if (kind === "glasses") {
    const p = glassesParts(id as GlassesStyle);
    return `${id}:${p.hidden}:${p.filled}:${p.lenses.length}:${p.lenses[0]?.length ?? 0}`;
  }
  if (kind === "outfit") {
    const pts = outfitPts(id as Outfit);
    return `${id}:${pts.length}:${pts[0][0]}:${outfitDetail(id as Outfit).length}`;
  }
  return `${id}:${extraMarkup(id as Extra).length}`;
}