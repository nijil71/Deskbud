// Built-in manga characters that ride the live Deskbud rig.
// Geometry is in the same spaces as the default buddy: face centre = 0,0 and
// torso origin at the hips, so head-turn, hair springs, blinks and IK still apply.

import type { Pt } from "./shapes.ts";
import type { HairParts, Tuft } from "./parts.ts";

export const CAST_IDS = ["ronin", "kaito", "sora", "nyx", "vesper", "sumi"] as const;
export type CastId = (typeof CAST_IDS)[number];

export interface CastColors {
  hair: string;
  skin: string;
  shirt: string;
  pants: string;
  accent: string;
  ink: string;
  paper: string;
  sleeve: string;
  iris: string;
}

export interface CastDef {
  id: CastId;
  name: string;
  colors: CastColors;
  head: Pt[];
  hair: HairParts;
  hairBack: string;
  bangs: string;
  strands: Pt[][];
  outfit: Pt[];
  outfitSvg: string;
  neckSvg: string;
  hatSvg: string;
  eyewear: "none" | "visor" | "specs";
  eyewearSvg: string;
  brows: string;
  restFace: string;
  shoeSvg: string;
  pocketSvg: string;
  thumb: string;
}

const INK = "#1a1614";
const SKIN = "#f3d7c4";
const PAPER = "#f7f1e6";

/** Sculpted anime head with a tapered jaw, so the chin clears the collar. */
export const HEAD_ANIME: Pt[] = [
  [-58, 0], [-56, -16], [-48, -34], [-32, -48], [-12, -56], [12, -57], [32, -50],
  [48, -36], [58, -16], [60, 2], [54, 20], [40, 36], [22, 46], [2, 50],
  [-18, 46], [-36, 36], [-50, 20],
];

/** Sloped shoulders, a narrow neck opening, and a flat tailored hem. Hem corners stay sharp so the blob smoother cannot round them into a pill. */
export function castTorso(shoulder: number, hem: number, top = -74): Pt[] {
  return [
    [-11, top], [-shoulder + 8, top + 1], [-shoulder, top + 12], [-shoulder + 1, -28],
    [-hem + 1, 4], [-hem, 12, 1], [hem, 12, 1], [hem - 1, 4],
    [shoulder - 1, -28], [shoulder, top + 12],
    [shoulder - 8, top + 1], [11, top], [0, top + 6],
  ];
}

function hair(mass: Pt[], tufts: Tuft[], shine: HairParts["shine"], lag: number): HairParts {
  return { hair: mass, tufts, shine, lag };
}

const shoeSneaker = (a: string, b: string, sole: string) => `
  <path d="M-11 1.2 Q-12 -3.4 -6.2 -5.2 L5.4 -5.4 Q11.2 -4.2 12.4 0.6 Q12.6 5.2 7.2 6.2 L-6.4 6.2 Q-11.4 5.4 -11 1.2z" fill="${a}" stroke="${INK}" stroke-width="1.7" stroke-linejoin="round"/>
  <path d="M-10.4 3.4 H11.2" stroke="${sole}" stroke-width="2.4" stroke-linecap="round"/>
  <path d="M-3.4 -5 V1.6" stroke="${INK}" stroke-width="1.3"/>
  <path d="M-1.2 -3.6 H4.6 M-1.2 -1.6 H5" stroke="${INK}" stroke-width="1.05"/>
  <path d="M6.2 -4.6 Q9.4 -1.2 8.6 3.2" fill="${b}" stroke="${INK}" stroke-width="1.2"/>
  <path d="M-8.6 -1.2 Q-4.4 -3.4 1.2 -1.6" fill="none" stroke="${b}" stroke-width="1.5"/>
`;

const shoeChunky = `
  <path d="M-12 0.6 Q-12.4 -4.2 -6 -6 L6.2 -6.2 Q12.4 -4.6 13 0.8 Q13.2 6.4 6.4 7.2 L-6.6 7.2 Q-12.2 6.2 -12 0.6z" fill="#efe8dc" stroke="${INK}" stroke-width="1.7" stroke-linejoin="round"/>
  <path d="M-11.4 4.2 H12" stroke="#2a2c30" stroke-width="3" stroke-linecap="round"/>
  <path d="M-4.2 -5.6 V2.2" stroke="${INK}" stroke-width="1.3"/>
  <path d="M-1.6 -3.8 H5.2 M-1.6 -1.6 H5.4" stroke="${INK}" stroke-width="1.05"/>
  <path d="M6.4 -5.2 L10.6 -1.4 L9.4 3.6 L5.6 3.2z" fill="#3a3d42" stroke="${INK}" stroke-width="1.15"/>
  <path d="M-9.2 -0.6 H2.4" stroke="#6b7348" stroke-width="1.6"/>
`;

const shoeBoot = `
  <path d="M-8.4 -7.4 H6.2 Q9.4 -6.6 9.6 -1.2 L10.4 4.6 Q10.2 6.6 6.4 6.8 H-6.6 Q-9.6 6.4 -9.2 3.2 L-8.8 -1.4z" fill="#1c1c22" stroke="${INK}" stroke-width="1.7" stroke-linejoin="round"/>
  <path d="M-8.6 4.4 H9.6" stroke="#0e0e12" stroke-width="2.2"/>
  <path d="M-6.4 -6.6 H5.2" stroke="#3a3a44" stroke-width="1.4"/>
  <path d="M-1.2 -6.2 V3.6" stroke="#4a4a56" stroke-width="1.1"/>
`;

const shoeTech = `
  <path d="M-11 0.8 Q-11.6 -3.8 -5.6 -5.4 L6 -5.6 Q11.4 -4.2 12.2 0.8 Q12.4 5.4 6.6 6.2 L-6.2 6.2 Q-11.2 5.4 -11 0.8z" fill="#dfe7ee" stroke="${INK}" stroke-width="1.7" stroke-linejoin="round"/>
  <path d="M-10.4 3.6 H11" stroke="#1a2230" stroke-width="2.3"/>
  <path d="M-2.8 -5 V1.8" stroke="${INK}" stroke-width="1.2"/>
  <path d="M5.8 -4.6 Q9.2 -1 8.4 3" fill="#243044" stroke="${INK}" stroke-width="1.15"/>
  <path d="M-8.4 -0.4 H3.2" stroke="#5ce1ff" stroke-width="1.35"/>
`;

const shoeLoafer = `
  <path d="M-10.4 1.4 Q-11 -2.6 -5.4 -4.4 L6.2 -4.2 Q11 -3 11.6 1.2 Q11.6 5 6.4 5.8 L-6 5.8 Q-10.6 5.2 -10.4 1.4z" fill="#2a2420" stroke="${INK}" stroke-width="1.7" stroke-linejoin="round"/>
  <path d="M-9.6 3.6 H10.6" stroke="#1a1614" stroke-width="1.8"/>
  <path d="M-4.6 -1.2 Q0.4 -3.4 5.4 -1.2" fill="none" stroke="#c4b49a" stroke-width="1.3"/>
  <path d="M-1.4 -2.2 H2.2" stroke="#c4b49a" stroke-width="1.5"/>
`;

const cargoPocket = `
  <path d="M5 14 h13 v15 h-13z" fill="#2a2e36" stroke="${INK}" stroke-width="1.35"/>
  <path d="M5 17.2 h13" stroke="${INK}" stroke-width="1.15"/>
  <path d="M10 17.2 v2.4" stroke="${INK}" stroke-width="1.1"/>
`;

const oliveStrap = `
  <path d="M7.2 12 h4.6 v22 h-4.6z" fill="#6b7348" stroke="${INK}" stroke-width="1.2"/>
  <path d="M6.8 22 h5.4 v3.4 h-5.4z" fill="#3a3d42" stroke="${INK}" stroke-width="1.05"/>
`;

function thumb(body: string): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 210">${body}</svg>`;
}

// ------------------------------------------------------------------ Ronin

const RONIN_HAIR = hair(
  [
    [-70, 8], [-76, -12], [-82, -32], [-74, -52], [-68, -68], [-48, -78],
    [-30, -90], [-8, -86], [10, -94], [28, -82], [46, -88], [62, -72],
    [76, -54], [80, -32], [74, -12], [70, 6], [56, -16], [42, -28],
    [24, -36], [6, -40], [-12, -38], [-30, -32], [-46, -22], [-58, -6],
  ],
  [
    { at: [-42, -78], pts: [[-16, 12], [-22, -6], [-18, -28, 1], [6, -12], [18, 12]] },
    { at: [2, -96], pts: [[-18, 10], [-10, -8], [2, -22, 1], [14, -8], [18, 10], [0, 16]] },
    { at: [44, -80], pts: [[-16, 12], [-6, -8], [18, -30, 1], [16, -6], [20, 14]] },
  ],
  [[-36, -58, -28, -70], [-8, -72, 0, -84], [24, -66, 32, -78], [48, -52, 54, -62]],
  1.2,
);

const ronin: CastDef = {
  id: "ronin",
  name: "Ronin",
  colors: { hair: "#1a1618", skin: SKIN, shirt: "#2c2e34", pants: "#1e2128", accent: "#9b2f36", ink: INK, paper: PAPER, sleeve: "#2c2e34", iris: "#3a3330" },
  head: HEAD_ANIME,
  hair: RONIN_HAIR,
  hairBack: `
    <path d="M-66 14 Q-82 -16 -72 -50 Q-56 -82 -16 -94 Q22 -100 56 -76 Q80 -48 70 -8 Q54 -34 22 -26 Q-10 -20 -40 -4 Q-56 8 -66 14z" fill="#141216" stroke="${INK}" stroke-width="2.4"/>
    <ellipse cx="4" cy="-112" rx="18" ry="15" fill="#1a1618" stroke="${INK}" stroke-width="2.4"/>
    <path d="M-10 -120 Q4 -134 20 -116" fill="none" stroke="#3a3338" stroke-width="1.7"/>
    <path d="M-8 -108 Q6 -100 18 -110" fill="none" stroke="#3a3338" stroke-width="1.4"/>
    <path d="M-16 -100 Q-28 -118 -8 -124" fill="none" stroke="#1a1618" stroke-width="4.2" stroke-linecap="round"/>
    <path d="M18 -102 Q34 -120 22 -128" fill="none" stroke="#1a1618" stroke-width="3.8" stroke-linecap="round"/>
  `,
  bangs: `
    <path d="M-50 -30 Q-42 -52 -22 -50 Q-18 -34 -28 -16 Q-42 -16 -50 -30z" fill="#1a1618" stroke="${INK}" stroke-width="1.6"/>
    <path d="M-14 -32 Q-2 -54 14 -48 Q10 -30 2 -14 Q-10 -16 -14 -32z" fill="#161418" stroke="${INK}" stroke-width="1.5"/>
    <path d="M16 -28 Q30 -50 48 -38 Q40 -20 28 -12 Q18 -16 16 -28z" fill="#1a1618" stroke="${INK}" stroke-width="1.5"/>
    <path d="M-54 -8 Q-60 10 -50 22" fill="none" stroke="#1a1618" stroke-width="3.4" stroke-linecap="round"/>
    <path d="M52 -10 Q58 8 48 20" fill="none" stroke="#1a1618" stroke-width="3.2" stroke-linecap="round"/>
    <path d="M-10 -52 Q-2 -66 10 -54" fill="none" stroke="#3d3638" stroke-width="1.6"/>
    <path d="M-40 -28 Q-34 -48 -22 -36" fill="none" stroke="#3a3338" stroke-width="1.5"/>
    <path d="M8 -30 Q16 -50 26 -34" fill="none" stroke="#3a3338" stroke-width="1.5"/>
    <path d="M-58 8 Q-50 -8 -46 10" fill="none" stroke="#2a2428" stroke-width="1.4"/>
  `,
  strands: [
    [[-58, -20], [-66, -36], [-62, -54], [-50, -46]],
    [[46, -22], [58, -38], [54, -56], [42, -48]],
    [[-10, -54], [-4, -70], [8, -66]],
    [[20, -52], [28, -68], [36, -58]],
  ],
  outfit: castTorso(36, 30, -72),
  outfitSvg: `
    <path d="M-15 -76 Q0 -64 15 -76 L17 -8 Q0 0 -17 -8z" fill="#f3efe6" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-6 -48 Q0 -40 8 -50" fill="none" stroke="#d8d0c4" stroke-width="1.4"/>
    <path d="M-5 -28 Q1 -22 7 -30" fill="none" stroke="#d8d0c4" stroke-width="1.3"/>
    <path d="M-4 -16 Q2 -12 6 -18" fill="none" stroke="#cfc6b8" stroke-width="1.2"/>
    <path d="M-38 -76 L-14 -72 L-16 12 L-42 10 Q-46 -28 -38 -76z" fill="#2c2e34" stroke="${INK}" stroke-width="2.3"/>
    <path d="M38 -76 L14 -72 L16 12 L42 10 Q46 -28 38 -76z" fill="#2c2e34" stroke="${INK}" stroke-width="2.3"/>
    <path d="M-36 2 H-18 M18 2 H36" stroke="#c8c2b4" stroke-width="1.6"/>
    <path d="M-35 6 H-19 M19 6 H35" stroke="#c8c2b4" stroke-width="1.25"/>
    <path d="M-34 9.5 H-20 M20 9.5 H34" stroke="#c8c2b4" stroke-width="1.15"/>
    <path d="M-28 -50 Q-22 -28 -26 -8" fill="none" stroke="#1a1c22" stroke-width="1.45"/>
    <path d="M28 -48 Q22 -26 26 -6" fill="none" stroke="#1a1c22" stroke-width="1.45"/>
    <path d="M-34 -60 Q-20 -52 -16 -68" fill="#24262c" opacity=".55"/>
    <path d="M34 -60 Q20 -52 16 -68" fill="#24262c" opacity=".55"/>
  `,
  neckSvg: `
    <path d="M-22 -44 Q-30 -30 -16 -22 Q0 -16 16 -22 Q30 -30 22 -44 Q8 -36 -8 -36 Q-16 -38 -22 -44z" fill="#9b2f36" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-14 -24 Q-24 4 -16 28 L-4 30 Q-8 6 -4 -22z" fill="#8e2a32" stroke="${INK}" stroke-width="1.9"/>
    <path d="M6 -22 Q16 6 10 30 L22 28 Q20 6 12 -24z" fill="#8e2a32" stroke="${INK}" stroke-width="1.9"/>
    <path d="M-15 14 h10 M11 14 h10" stroke="#6e2028" stroke-width="1.3"/>
    <path d="M-14 18 h9 M12 18 h9" stroke="#6e2028" stroke-width="1.2"/>
    <path d="M-13 22 h8 M13 22 h8" stroke="#6e2028" stroke-width="1.1"/>
  `,
  hatSvg: "",
  eyewear: "none",
  eyewearSvg: "",
  brows: `<path d="M-40 -9 Q-28 -13 -18 -9" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/><path d="M18 -9 Q28 -13 40 -9" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/>`,
  restFace: `<path d="M-1 20 Q2 24 0 28" fill="none" stroke="${INK}" stroke-width="1.7" stroke-linecap="round"/><path d="M-7 37 H7" fill="none" stroke="${INK}" stroke-width="2.1" stroke-linecap="round"/>`,
  shoeSvg: shoeSneaker("#f4f1ea", "#2c2e34", "#1e2128"),
  pocketSvg: cargoPocket,
  thumb: thumb(`
    <ellipse cx="80" cy="198" rx="28" ry="5" fill="#000" opacity=".12"/>
    <ellipse cx="82" cy="28" rx="14" ry="12" fill="#1a1618" stroke="${INK}" stroke-width="2"/>
    <path d="M46 86 Q42 48 80 34 Q118 48 114 88 Q96 70 80 72 Q62 70 46 86z" fill="#1a1618" stroke="${INK}" stroke-width="2.2"/>
    <path d="M54 78 Q62 58 78 60 Q74 78 64 86z" fill="#1a1618"/>
    <path d="M78 74 Q90 56 106 64 Q100 80 88 88z" fill="#161418"/>
    <ellipse cx="80" cy="92" rx="30" ry="32" fill="${SKIN}" stroke="${INK}" stroke-width="3"/>
    <path d="M56 88 Q66 80 76 88" fill="none" stroke="${INK}" stroke-width="2.6"/>
    <path d="M84 88 Q94 80 104 88" fill="none" stroke="${INK}" stroke-width="2.6"/>
    <ellipse cx="66" cy="92" rx="6" ry="5" fill="#3a3330"/><ellipse cx="94" cy="92" rx="6" ry="5" fill="#3a3330"/>
    <circle cx="67.6" cy="90.2" r="1.5" fill="#fff"/><circle cx="95.6" cy="90.2" r="1.5" fill="#fff"/>
    <path d="M74 108 Q80 110 86 108" fill="none" stroke="${INK}" stroke-width="2"/>
    <path d="M50 124 Q80 140 110 124 L116 172 H44z" fill="#2c2e34" stroke="${INK}" stroke-width="2.6"/>
    <path d="M66 126 Q80 134 94 126 L92 156 Q80 160 68 156z" fill="#f3efe6" stroke="${INK}" stroke-width="1.8"/>
    <path d="M56 120 Q80 134 104 120 Q96 110 80 112 Q64 110 56 120z" fill="#9b2f36" stroke="${INK}" stroke-width="2"/>
    <path d="M64 130 L60 158 M96 130 L100 158" stroke="#8e2a32" stroke-width="7" stroke-linecap="round"/>
    <path d="M62 172 v18 M98 172 v18" stroke="#1e2128" stroke-width="13" stroke-linecap="round"/>
    <path d="M50 192 h20 M90 192 h20" stroke="#f4f1ea" stroke-width="8" stroke-linecap="round"/>
  `),
};

// ------------------------------------------------------------------ Sora

const SORA_HAIR = hair(
  [
    [-64, 6], [-70, -14], [-76, -32], [-66, -50], [-58, -64], [-36, -70],
    [-14, -76], [8, -72], [28, -76], [48, -64], [64, -46], [70, -24],
    [66, -4], [62, 8], [48, -14], [32, -26], [12, -34], [-8, -32],
    [-28, -26], [-44, -14], [-56, 0],
  ],
  [
    { at: [-36, -70], pts: [[-14, 10], [-16, -6], [-8, -22, 1], [8, -8], [14, 10]] },
    { at: [6, -78], pts: [[-14, 10], [-8, -8], [4, -24, 1], [14, -6], [16, 10]] },
    { at: [38, -68], pts: [[-12, 10], [-4, -6], [14, -20, 1], [14, -2], [16, 12]] },
  ],
  [[-28, -50, -22, -60], [8, -56, 14, -66], [34, -46, 40, -54]],
  1.05,
);

const sora: CastDef = {
  id: "sora",
  name: "Sora",
  colors: { hair: "#242228", skin: SKIN, shirt: "#efe6d4", pants: "#2a2c30", accent: "#6b7348", ink: INK, paper: PAPER, sleeve: "#efe6d4", iris: "#3d3834" },
  head: HEAD_ANIME,
  hair: SORA_HAIR,
  hairBack: `
    <path d="M-58 6 Q-70 -22 -58 -50 Q-36 -74 0 -78 Q38 -74 58 -48 Q70 -20 56 8 Q40 -18 8 -16 Q-24 -14 -58 6z" fill="#242228" stroke="${INK}" stroke-width="2.3"/>
    <path d="M-46 -8 Q-54 16 -40 28" fill="none" stroke="#242228" stroke-width="7" stroke-linecap="round"/>
    <path d="M44 -6 Q54 18 38 30" fill="none" stroke="#242228" stroke-width="6.5" stroke-linecap="round"/>
  `,
  bangs: `
    <path d="M-48 -22 Q-40 -46 -14 -48 Q-12 -28 -24 -10 Q-38 -10 -48 -22z" fill="#242228" stroke="${INK}" stroke-width="1.5"/>
    <path d="M-8 -24 Q6 -48 26 -40 Q18 -22 8 -8 Q-2 -12 -8 -24z" fill="#201e24" stroke="${INK}" stroke-width="1.4"/>
    <path d="M22 -18 Q36 -40 50 -28 Q42 -12 30 -4 Q22 -8 22 -18z" fill="#242228" stroke="${INK}" stroke-width="1.4"/>
    <path d="M-52 -6 Q-58 10 -48 20" fill="none" stroke="#242228" stroke-width="3.2" stroke-linecap="round"/>
    <path d="M50 -8 Q56 8 46 18" fill="none" stroke="#242228" stroke-width="3" stroke-linecap="round"/>
  `,
  strands: [
    [[-52, -18], [-60, -32], [-54, -48]],
    [[40, -16], [52, -30], [46, -46]],
    [[-6, -46], [2, -60], [12, -52]],
  ],
  outfit: castTorso(40, 34, -70),
  outfitSvg: `
    <path d="M-30 -76 Q-38 -98 0 -104 Q38 -98 30 -76" fill="#e7dcc8" stroke="${INK}" stroke-width="2.3"/>
    <path d="M-20 -74 Q0 -56 20 -74" fill="none" stroke="${INK}" stroke-width="1.9"/>
    <path d="M-8 -70 Q-10 -42 -7 -18" fill="none" stroke="#2a2c30" stroke-width="1.8"/>
    <path d="M8 -70 Q10 -42 7 -18" fill="none" stroke="#2a2c30" stroke-width="1.8"/>
    <circle cx="-7" cy="-16" r="1.8" fill="#2a2c30"/><circle cx="7" cy="-16" r="1.8" fill="#2a2c30"/>
    <path d="M-28 -6 H28 L27 11 H-27 Z" fill="#e4d8c4" stroke="${INK}" stroke-width="1.9"/>
    <path d="M-34 -48 Q-26 -28 -30 -8" fill="none" stroke="#d4c8b4" stroke-width="1.6"/>
    <path d="M34 -46 Q26 -26 30 -6" fill="none" stroke="#d4c8b4" stroke-width="1.6"/>
    <path d="M-38 2 H-22 M22 2 H38" stroke="#d8ccb8" stroke-width="2.3"/>
    <path d="M-36 -62 Q-22 -54 -18 -70" fill="#d9cdb8" opacity=".7"/>
  `,
  neckSvg: `
    <path d="M-28 -46 Q-34 -34 -20 -28" fill="none" stroke="#2a2c30" stroke-width="5.6" stroke-linecap="round"/>
    <path d="M28 -46 Q34 -34 20 -28" fill="none" stroke="#2a2c30" stroke-width="5.6" stroke-linecap="round"/>
    <ellipse cx="-28" cy="-36" rx="13" ry="15" fill="#2f3238" stroke="${INK}" stroke-width="2.1"/>
    <ellipse cx="28" cy="-36" rx="13" ry="15" fill="#2f3238" stroke="${INK}" stroke-width="2.1"/>
    <ellipse cx="-28" cy="-36" rx="6.4" ry="8" fill="#1c1e22"/>
    <ellipse cx="28" cy="-36" rx="6.4" ry="8" fill="#1c1e22"/>
    <path d="M-28 -44 Q-28 -32 -28 -28" stroke="#6a6e76" stroke-width="1.4"/>
    <path d="M28 -44 Q28 -32 28 -28" stroke="#6a6e76" stroke-width="1.4"/>
    <path d="M-14 -44 Q0 -36 14 -44" fill="none" stroke="#2a2c30" stroke-width="3.8"/>
  `,
  hatSvg: `
    <g transform="rotate(-12) translate(0,-26)">
      <path d="M-68 -6 Q-64 -54 0 -62 Q64 -54 68 -6 Q42 -20 0 -18 Q-42 -20 -68 -6z" fill="#3a3d42" stroke="${INK}" stroke-width="2.5"/>
      <ellipse cx="0" cy="-2" rx="80" ry="14" fill="#34373c" stroke="${INK}" stroke-width="2.4"/>
      <path d="M-54 -8 Q0 -20 54 -8" fill="none" stroke="#2a2c30" stroke-width="1.5" stroke-dasharray="3.2 2.4"/>
      <rect x="28" y="-40" width="18" height="9" rx="1.6" fill="#c4b48a" stroke="${INK}" stroke-width="1.3"/>
    </g>
  `,
  eyewear: "none",
  eyewearSvg: "",
  brows: `<path d="M-40 -6 Q-28 -11 -18 -7" fill="none" stroke="${INK}" stroke-width="2.1" stroke-linecap="round"/><path d="M18 -7 Q28 -12 40 -6" fill="none" stroke="${INK}" stroke-width="2.1" stroke-linecap="round"/>`,
  restFace: `<path d="M0 20 Q3 24 1 28" fill="none" stroke="${INK}" stroke-width="1.6" stroke-linecap="round"/><path d="M-8 36 Q2 42 10 35" fill="none" stroke="${INK}" stroke-width="2.1" stroke-linecap="round"/>`,
  shoeSvg: shoeChunky,
  pocketSvg: oliveStrap,
  thumb: thumb(`
    <ellipse cx="80" cy="198" rx="28" ry="5" fill="#000" opacity=".12"/>
    <g transform="rotate(-12 80 50)">
      <path d="M38 56 Q42 22 80 18 Q118 22 122 56 Q98 46 80 48 Q62 46 38 56z" fill="#3a3d42" stroke="${INK}" stroke-width="2.4"/>
      <ellipse cx="80" cy="58" rx="46" ry="10" fill="#34373c" stroke="${INK}" stroke-width="2.2"/>
      <rect x="96" y="34" width="12" height="7" rx="1.2" fill="#c4b48a" stroke="${INK}" stroke-width="1.1"/>
    </g>
    <path d="M52 80 Q50 64 64 60 Q80 54 98 62 Q110 72 106 86" fill="#242228"/>
    <ellipse cx="80" cy="92" rx="29" ry="31" fill="${SKIN}" stroke="${INK}" stroke-width="3"/>
    <path d="M56 88 Q66 80 76 88" fill="none" stroke="${INK}" stroke-width="2.5"/>
    <path d="M84 88 Q94 80 104 88" fill="none" stroke="${INK}" stroke-width="2.5"/>
    <ellipse cx="66" cy="92" rx="5.6" ry="4.6" fill="#3d3834"/><ellipse cx="94" cy="92" rx="5.6" ry="4.6" fill="#3d3834"/>
    <circle cx="67.5" cy="90.2" r="1.4" fill="#fff"/><circle cx="95.5" cy="90.2" r="1.4" fill="#fff"/>
    <path d="M74 108 Q82 112 88 107" fill="none" stroke="${INK}" stroke-width="2"/>
    <ellipse cx="52" cy="126" rx="8" ry="10" fill="#3a3d42" stroke="${INK}" stroke-width="1.8"/>
    <ellipse cx="108" cy="126" rx="8" ry="10" fill="#3a3d42" stroke="${INK}" stroke-width="1.8"/>
    <path d="M46 132 Q80 148 114 132 L118 174 H42z" fill="#efe6d4" stroke="${INK}" stroke-width="2.6"/>
    <path d="M70 136 Q68 150 70 160 M90 136 Q92 150 90 160" stroke="#2a2c30" stroke-width="1.6"/>
    <path d="M60 154 Q80 162 100 154" fill="none" stroke="${INK}" stroke-width="1.6"/>
    <path d="M62 174 v16 M98 174 v16" stroke="#2a2c30" stroke-width="14" stroke-linecap="round"/>
    <path d="M48 192 h22 M90 192 h22" stroke="#efe8dc" stroke-width="9" stroke-linecap="round"/>
  `),
};

// ------------------------------------------------------------------ Kaito

const KAITO_HAIR = hair(
  [
    [-66, 4, 1], [-74, -14], [-86, -28, 1], [-70, -40], [-90, -58, 1], [-62, -64],
    [-78, -86, 1], [-48, -74], [-58, -108, 1], [-28, -84], [-22, -118, 1], [2, -90],
    [12, -124, 1], [28, -92], [46, -116, 1], [44, -82], [74, -100, 1], [62, -70],
    [90, -72, 1], [70, -46], [86, -26, 1], [66, -12], [70, 6, 1], [52, -8],
    [42, -24], [28, -18, 1], [16, -34], [2, -28, 1], [-12, -38], [-28, -24],
    [-40, -30], [-48, -10, 1], [-58, -20], [-62, 2],
  ],
  [
    { at: [-40, -82], pts: [[-16, 12], [-22, -8], [-26, -40, 1], [6, -14], [18, 12]] },
    { at: [4, -96], pts: [[-16, 12], [-8, -14], [4, -48, 1], [16, -12], [20, 12]] },
    { at: [42, -84], pts: [[-14, 12], [-4, -10], [22, -42, 1], [18, -6], [20, 14]] },
  ],
  [[-34, -62, -26, -76], [-4, -78, 4, -92], [26, -70, 34, -84], [50, -54, 56, -66]],
  1.25,
);

const kaito: CastDef = {
  id: "kaito",
  name: "Kaito",
  colors: { hair: "#ece8e0", skin: SKIN, shirt: "#1c1c22", pants: "#1a1a20", accent: "#c8c2b4", ink: INK, paper: PAPER, sleeve: "#1c1c22", iris: "#4a5560" },
  head: HEAD_ANIME,
  hair: KAITO_HAIR,
  hairBack: `
    <path d="M-62 2 L-78 -28 L-70 -52 L-86 -70 L-58 -78 L-68 -104 L-36 -88 L-28 -116 L-4 -92 L8 -120 L24 -90 L48 -112 L46 -80 L78 -92 L66 -62 L88 -48 L70 -24 L76 4 L54 -16 L28 -22 L4 -18 L-22 -24 L-46 -12 Z" fill="#e8e4dc" stroke="${INK}" stroke-width="2.6" stroke-linejoin="round"/>
  `,
  bangs: `
    <path d="M-50 -32 L-42 -52 L-34 -34 L-24 -56 L-14 -32 L-4 -58 L6 -30 L16 -54 L26 -28 L36 -48 L48 -26 Q26 -20 0 -22 Q-26 -20 -50 -32z" fill="#ece8e0" stroke="${INK}" stroke-width="1.7" stroke-linejoin="round"/>
    <path d="M-30 -38 Q-24 -50 -18 -36 M-8 -36 Q-2 -52 4 -34 M16 -34 Q22 -48 28 -32" fill="none" stroke="${INK}" stroke-width="1.2" stroke-linecap="round"/>
    <path d="M-54 -10 Q-60 8 -50 20" fill="none" stroke="#ece8e0" stroke-width="3.2" stroke-linecap="round"/>
    <path d="M52 -12 Q58 6 48 18" fill="none" stroke="#ece8e0" stroke-width="3" stroke-linecap="round"/>
  `,
  strands: [
    [[-60, -24], [-72, -42], [-64, -62]],
    [[50, -22], [64, -40], [56, -60]],
    [[-8, -58], [-2, -78], [10, -70]],
    [[18, -56], [26, -76], [36, -64]],
  ],
  outfit: castTorso(34, 28, -76),
  outfitSvg: `
    <path d="M-16 -80 Q0 -92 16 -80 L14 -62 Q0 -70 -14 -62z" fill="#141418" stroke="${INK}" stroke-width="2.1"/>
    <path d="M-30 -76 L-8 -64 L-10 12 L-38 10 Q-42 -28 -30 -76z" fill="#1c1c22" stroke="${INK}" stroke-width="2.2"/>
    <path d="M30 -76 L8 -64 L10 12 L38 10 Q42 -28 30 -76z" fill="#1c1c22" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-8 -60 L0 -50 L8 -60" fill="none" stroke="#c8c2b4" stroke-width="1.6"/>
    <circle cx="0" cy="-40" r="1.8" fill="#d8d2c6"/><circle cx="0" cy="-26" r="1.8" fill="#d8d2c6"/><circle cx="0" cy="-12" r="1.8" fill="#d8d2c6"/><circle cx="0" cy="2" r="1.8" fill="#d8d2c6"/>
    <path d="M-26 -48 Q-20 -28 -24 -8" fill="none" stroke="#2a2a32" stroke-width="1.4"/>
    <path d="M26 -46 Q20 -26 24 -6" fill="none" stroke="#2a2a32" stroke-width="1.4"/>
    <path d="M-28 -68 L-16 -62" stroke="#3a3a44" stroke-width="1.5"/>
    <path d="M28 -68 L16 -62" stroke="#3a3a44" stroke-width="1.5"/>
  `,
  neckSvg: "",
  hatSvg: "",
  eyewear: "none",
  eyewearSvg: "",
  brows: `<path d="M-42 -8 L-28 -16 L-16 -10" fill="none" stroke="${INK}" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/><path d="M16 -10 L28 -16 L42 -8" fill="none" stroke="${INK}" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>`,
  restFace: `<path d="M1 20 Q4 25 1 29" fill="none" stroke="${INK}" stroke-width="1.6" stroke-linecap="round"/><path d="M-8 36 Q2 40 11 34" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/>`,
  shoeSvg: shoeBoot,
  pocketSvg: "",
  thumb: thumb(`
    <ellipse cx="80" cy="198" rx="28" ry="5" fill="#000" opacity=".12"/>
    <path d="M46 80 L54 28 L68 58 L80 18 L92 58 L108 26 L116 80z" fill="#ece8e0" stroke="${INK}" stroke-width="2.4"/>
    <ellipse cx="80" cy="88" rx="27" ry="29" fill="${SKIN}" stroke="${INK}" stroke-width="3"/>
    <path d="M58 84 Q66 76 74 84" fill="none" stroke="${INK}" stroke-width="2.4"/>
    <path d="M86 84 Q94 76 102 84" fill="none" stroke="${INK}" stroke-width="2.4"/>
    <ellipse cx="66" cy="88" rx="5.2" ry="4.2" fill="#4a5560"/><ellipse cx="94" cy="88" rx="5.2" ry="4.2" fill="#4a5560"/>
    <circle cx="67.4" cy="86.6" r="1.3" fill="#fff"/><circle cx="95.4" cy="86.6" r="1.3" fill="#fff"/>
    <path d="M73 103 Q82 108 89 102" fill="none" stroke="${INK}" stroke-width="2"/>
    <path d="M52 118 Q80 132 108 118 L112 168 H48z" fill="#1c1c22" stroke="${INK}" stroke-width="2.6"/>
    <path d="M68 118 Q80 108 92 118" fill="#141418" stroke="${INK}" stroke-width="1.8"/>
    <path d="M62 168 v22 M98 168 v22" stroke="#1a1a20" stroke-width="12" stroke-linecap="round"/>
    <path d="M52 190 h18 M90 190 h18" stroke="#1c1c22" stroke-width="8" stroke-linecap="round"/>
  `),
};

// ------------------------------------------------------------------ Nyx

const NYX_HAIR = hair(
  [
    [-66, 14], [-72, -6], [-74, -26], [-66, -44], [-68, -58], [-48, -66],
    [-30, -76], [-8, -72], [10, -78], [30, -66], [48, -68], [60, -48],
    [68, -26], [62, -4], [66, 14], [50, 6], [40, -16], [24, -30],
    [6, -34], [-12, -30], [-30, -22], [-44, -8], [-56, 6], [-62, 16],
  ],
  [
    { at: [-44, -68], pts: [[-14, 10], [-18, -6], [-10, -24, 1], [8, -8], [14, 10]] },
    { at: [2, -78], pts: [[-14, 10], [-6, -8], [6, -22, 1], [14, -6], [16, 10]] },
    { at: [40, -66], pts: [[-12, 10], [-2, -6], [16, -18, 1], [14, 0], [16, 12]] },
  ],
  [[-30, -50, -24, -60], [10, -56, 16, -66], [36, -44, 42, -52]],
  1.1,
);

const nyx: CastDef = {
  id: "nyx",
  name: "Nyx",
  colors: { hair: "#1c1824", skin: SKIN, shirt: "#1a2230", pants: "#161c28", accent: "#5ce1ff", ink: INK, paper: PAPER, sleeve: "#1a2230", iris: "#2c3848" },
  head: HEAD_ANIME,
  hair: NYX_HAIR,
  hairBack: `
    <path d="M-60 12 Q-70 -12 -58 -40 Q-40 -66 -6 -72 Q28 -70 52 -46 Q66 -18 56 14 Q42 -8 14 -12 Q-16 -10 -42 6 Q-54 14 -60 12z" fill="#1c1824" stroke="${INK}" stroke-width="2.3"/>
    <path d="M-52 8 Q-62 32 -46 42" fill="none" stroke="#1c1824" stroke-width="6.2" stroke-linecap="round"/>
    <path d="M48 4 Q62 18 54 34" fill="none" stroke="#1c1824" stroke-width="5.4" stroke-linecap="round"/>
  `,
  bangs: `
    <path d="M-54 -22 Q-46 -46 -16 -48 Q-26 -30 -40 -18 Q-50 -16 -54 -22z" fill="#1c1824" stroke="${INK}" stroke-width="1.5"/>
    <path d="M-6 -24 Q10 -46 30 -38 Q18 -24 6 -16 Q-2 -18 -6 -24z" fill="#18141f" stroke="${INK}" stroke-width="1.4"/>
    <path d="M26 -18 Q42 -34 54 -18 Q46 -6 34 -8 Q28 -12 26 -18z" fill="#1c1824" stroke="${INK}" stroke-width="1.4"/>
    <path d="M-56 -2 Q-64 16 -52 28" fill="none" stroke="#1c1824" stroke-width="3.6" stroke-linecap="round"/>
    <path d="M50 2 Q58 22 46 34" fill="none" stroke="#1c1824" stroke-width="3.2" stroke-linecap="round"/>
  `,
  strands: [
    [[-56, -16], [-66, -30], [-58, -48]],
    [[42, -14], [56, -28], [48, -44]],
    [[-4, -48], [6, -62], [16, -52]],
  ],
  outfit: castTorso(33, 27, -76),
  outfitSvg: `
    <path d="M-18 -80 L-8 -68 L8 -80 L16 -64 L-16 -62 Z" fill="#141a24" stroke="${INK}" stroke-width="2"/>
    <path d="M-2 -62 V12" stroke="#5ce1ff" stroke-width="1.7"/>
    <path d="M-32 -70 L-16 -62" stroke="#3a4658" stroke-width="2.4"/>
    <path d="M32 -68 L16 -60" stroke="#3a4658" stroke-width="2.4"/>
    <path d="M-30 -36 H-14 M14 -36 H30" stroke="#2c3848" stroke-width="1.5"/>
    <path d="M-18 -48 L16 -28" stroke="#5ce1ff" stroke-width="2.2"/>
    <rect x="10" y="-34" width="10" height="6" rx="1.2" fill="#243044" stroke="${INK}" stroke-width="1.1"/>
    <path d="M-26 -20 Q-20 -4 -24 10" fill="none" stroke="#243044" stroke-width="1.4"/>
    <path d="M26 -18 Q20 -2 24 10" fill="none" stroke="#243044" stroke-width="1.4"/>
  `,
  neckSvg: "",
  hatSvg: "",
  eyewear: "visor",
  eyewearSvg: `
    <path d="M-46 0 Q-40 -12 0 -14 Q40 -12 46 0 Q40 12 0 14 Q-40 12 -46 0z" fill="#5ce1ff" fill-opacity=".38" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-32 -5 L-14 -9 M10 -8 L30 -2" stroke="#e8fbff" stroke-width="1.7" stroke-linecap="round" opacity=".95"/>
  `,
  brows: `<path d="M-40 -8 L-28 -13 L-18 -9" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/><path d="M18 -9 L28 -13 L40 -8" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/>`,
  restFace: `<path d="M0 20 L2 26" fill="none" stroke="${INK}" stroke-width="1.6" stroke-linecap="round"/><path d="M-6 37 H6" fill="none" stroke="${INK}" stroke-width="2" stroke-linecap="round"/>`,
  shoeSvg: shoeTech,
  pocketSvg: "",
  thumb: thumb(`
    <ellipse cx="80" cy="198" rx="28" ry="5" fill="#000" opacity=".12"/>
    <path d="M50 86 Q46 48 78 34 Q96 48 92 78 Q70 62 50 86z" fill="#1c1824"/>
    <path d="M78 36 Q118 42 112 88 Q96 70 78 74z" fill="#18141f" stroke="${INK}" stroke-width="2"/>
    <ellipse cx="80" cy="88" rx="27" ry="29" fill="${SKIN}" stroke="${INK}" stroke-width="3"/>
    <path d="M54 86 Q80 74 106 86 Q80 98 54 86z" fill="#5ce1ff" fill-opacity=".55" stroke="${INK}" stroke-width="2"/>
    <path d="M62 84 L74 80" stroke="#e8fbff" stroke-width="1.6"/>
    <path d="M52 118 Q80 132 108 118 L112 168 H48z" fill="#1a2230" stroke="${INK}" stroke-width="2.6"/>
    <path d="M80 120 V164" stroke="#5ce1ff" stroke-width="1.6"/>
    <path d="M62 168 v22 M98 168 v22" stroke="#161c28" stroke-width="12" stroke-linecap="round"/>
    <path d="M52 190 h18 M90 190 h18" stroke="#dfe7ee" stroke-width="8" stroke-linecap="round"/>
  `),
};

// ------------------------------------------------------------------ Vesper

const VESPER_HAIR = hair(
  [
    [-72, 20], [-78, -2], [-84, -22], [-72, -42], [-78, -60], [-52, -68],
    [-38, -80], [-14, -74], [6, -82], [30, -68], [52, -74], [66, -52],
    [78, -30], [68, -8], [74, 18], [56, 10], [46, -12], [28, -26],
    [8, -32], [-12, -28], [-32, -20], [-48, -6], [-60, 10], [-66, 22],
  ],
  [
    { at: [-40, -72], pts: [[-16, 12], [-14, -6], [-6, -24, 1], [10, -8], [16, 12]] },
    { at: [6, -80], pts: [[-14, 10], [-6, -8], [6, -22, 1], [16, -6], [16, 12]] },
    { at: [42, -70], pts: [[-12, 10], [-4, -6], [14, -20, 1], [16, -2], [16, 12]] },
  ],
  [[-32, -52, -26, -62], [8, -58, 14, -68], [36, -46, 42, -54]],
  1.3,
);

const vesper: CastDef = {
  id: "vesper",
  name: "Vesper",
  colors: { hair: "#3a2a28", skin: SKIN, shirt: "#3d3148", pants: "#2a2430", accent: "#c4a46a", ink: INK, paper: PAPER, sleeve: "#3d3148", iris: "#4a3a48" },
  head: HEAD_ANIME,
  hair: VESPER_HAIR,
  hairBack: `
    <path d="M-68 20 Q-82 -8 -68 -42 Q-46 -74 -6 -80 Q36 -78 64 -50 Q82 -18 68 22 Q50 -6 16 -8 Q-22 -6 -50 12 Q-62 20 -68 20z" fill="#3a2a28" stroke="${INK}" stroke-width="2.3"/>
    <path d="M-56 16 Q-68 42 -50 54" fill="none" stroke="#3a2a28" stroke-width="8" stroke-linecap="round"/>
    <path d="M54 14 Q68 40 50 54" fill="none" stroke="#3a2a28" stroke-width="7.5" stroke-linecap="round"/>
  `,
  bangs: `
    <path d="M-48 -12 Q-40 -44 -14 -46 Q-16 -20 -30 -4 Q-42 -4 -48 -12z" fill="#3a2a28"/>
    <path d="M-10 -14 Q4 -46 26 -40 Q18 -16 6 -2 Q-4 -6 -10 -14z" fill="#342624"/>
    <path d="M18 -10 Q34 -36 50 -24 Q42 -4 28 6 Q20 0 18 -10z" fill="#3a2a28"/>
    <path d="M-52 -4 Q-58 12 -48 22" fill="none" stroke="#3a2a28" stroke-width="3.2" stroke-linecap="round"/>
    <path d="M50 -6 Q56 10 46 20" fill="none" stroke="#3a2a28" stroke-width="3" stroke-linecap="round"/>
  `,
  strands: [
    [[-54, -14], [-64, -28], [-56, -46]],
    [[44, -12], [58, -26], [50, -44]],
    [[-8, -46], [0, -60], [12, -52]],
  ],
  outfit: castTorso(38, 34, -72),
  outfitSvg: `
    <path d="M-42 -74 Q0 -54 42 -74 L48 10 H-48 Z" fill="#3d3148" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-14 -72 Q0 -62 14 -72" fill="none" stroke="#c4a46a" stroke-width="1.8"/>
    <circle cx="0" cy="-64" r="3" fill="#c4a46a" stroke="${INK}" stroke-width="1.1"/>
    <path d="M-4 -66 Q0 -70 4 -66 Q0 -62 -4 -66z" fill="#efe6c8"/>
    <path d="M-16 -48 Q0 -34 16 -48 L15 8 H-15 Z" fill="#4a3d56" stroke="${INK}" stroke-width="1.7"/>
    <path d="M-32 -40 Q-24 -18 -28 6" fill="none" stroke="#2e2438" stroke-width="1.4"/>
    <path d="M32 -38 Q24 -16 28 6" fill="none" stroke="#2e2438" stroke-width="1.4"/>
    <path d="M-36 -20 Q-20 -12 -8 -22" fill="none" stroke="#2a2234" stroke-width="1.3"/>
  `,
  neckSvg: "",
  hatSvg: `
    <g transform="rotate(-8) translate(0,-10)">
      <path d="M-4 -136 Q18 -100 10 -50 Q-2 -46 -20 -50 Q-8 -100 -4 -136z" fill="#3a2a4a" stroke="${INK}" stroke-width="2.3" stroke-linejoin="round"/>
      <path d="M-82 -38 Q-40 -58 0 -52 Q40 -58 82 -38 Q48 -24 0 -28 Q-48 -24 -82 -38z" fill="#342644" stroke="${INK}" stroke-width="2.3"/>
      <path d="M-30 -54 Q0 -60 30 -54" fill="none" stroke="#c4a46a" stroke-width="3.4"/>
      <rect x="-6" y="-60" width="12" height="10" rx="1.5" fill="#c4a46a" stroke="${INK}" stroke-width="1.3"/>
    </g>
  `,
  eyewear: "specs",
  eyewearSvg: `
    <circle cx="-28" cy="4" r="13" fill="none" stroke="${INK}" stroke-width="2.2"/>
    <circle cx="28" cy="4" r="13" fill="none" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-15 4 H15" stroke="${INK}" stroke-width="2"/>
    <path d="M-41 2 L-52 0 M41 2 L52 0" stroke="${INK}" stroke-width="2"/>
  `,
  brows: `<path d="M-40 -7 Q-28 -12 -18 -8" fill="none" stroke="${INK}" stroke-width="2.1" stroke-linecap="round"/><path d="M18 -8 Q28 -12 40 -7" fill="none" stroke="${INK}" stroke-width="2.1" stroke-linecap="round"/>`,
  restFace: `<path d="M-1 20 Q2 24 0 28" fill="none" stroke="${INK}" stroke-width="1.6" stroke-linecap="round"/><path d="M-8 36 Q0 42 8 36" fill="none" stroke="${INK}" stroke-width="2.1" stroke-linecap="round"/>`,
  shoeSvg: shoeBoot,
  pocketSvg: "",
  thumb: thumb(`
    <ellipse cx="80" cy="198" rx="28" ry="5" fill="#000" opacity=".12"/>
    <path d="M78 16 L92 52 L68 52z" fill="#3a2a4a" stroke="${INK}" stroke-width="2.2"/>
    <path d="M40 56 Q80 44 120 56 Q100 66 80 64 Q60 66 40 56z" fill="#342644" stroke="${INK}" stroke-width="2.2"/>
    <path d="M52 78 Q48 60 64 54 Q80 46 98 56 Q110 66 106 82" fill="#3a2a28"/>
    <ellipse cx="80" cy="90" rx="26" ry="28" fill="${SKIN}" stroke="${INK}" stroke-width="3"/>
    <circle cx="68" cy="90" r="8" fill="none" stroke="${INK}" stroke-width="2"/>
    <circle cx="92" cy="90" r="8" fill="none" stroke="${INK}" stroke-width="2"/>
    <path d="M76 90 H84" stroke="${INK}" stroke-width="1.8"/>
    <ellipse cx="68" cy="90" rx="3.4" ry="3" fill="#4a3a48"/><ellipse cx="92" cy="90" rx="3.4" ry="3" fill="#4a3a48"/>
    <path d="M74 104 Q80 107 86 104" fill="none" stroke="${INK}" stroke-width="1.8"/>
    <path d="M46 120 Q80 136 114 120 L118 168 H42z" fill="#3d3148" stroke="${INK}" stroke-width="2.6"/>
    <path d="M62 168 v22 M98 168 v22" stroke="#2a2430" stroke-width="12" stroke-linecap="round"/>
    <path d="M52 190 h18 M90 190 h18" stroke="#1c1c22" stroke-width="8" stroke-linecap="round"/>
  `),
};

// ------------------------------------------------------------------ Sumi

const SUMI_HAIR = hair(
  [
    [-64, 8], [-70, -12], [-78, -30], [-66, -48], [-70, -64], [-46, -70],
    [-30, -80], [-6, -74], [12, -82], [34, -68], [54, -72], [64, -50],
    [74, -28], [66, -8], [68, 10], [52, -8], [38, -22], [18, -32],
    [0, -36], [-18, -30], [-36, -20], [-50, -6], [-58, 8],
  ],
  [
    { at: [-34, -70], pts: [[-14, 10], [-12, -6], [-4, -20, 1], [10, -6], [14, 10]] },
    { at: [8, -76], pts: [[-12, 10], [-6, -6], [6, -20, 1], [14, -4], [14, 10]] },
    { at: [38, -66], pts: [[-12, 10], [-2, -4], [12, -16, 1], [14, 0], [14, 12]] },
  ],
  [[-26, -50, -20, -60], [10, -56, 16, -66], [32, -44, 38, -52]],
  1,
);

const sumi: CastDef = {
  id: "sumi",
  name: "Sumi",
  colors: { hair: "#2a2420", skin: SKIN, shirt: "#efe6d6", pants: "#2c2824", accent: "#8a7a62", ink: INK, paper: PAPER, sleeve: "#efe6d6", iris: "#3a342e" },
  head: HEAD_ANIME,
  hair: SUMI_HAIR,
  hairBack: `
    <path d="M-60 8 Q-72 -18 -58 -48 Q-36 -72 0 -76 Q38 -72 58 -46 Q70 -18 56 10 Q40 -16 8 -14 Q-24 -12 -60 8z" fill="#2a2420" stroke="${INK}" stroke-width="2.6"/>
  `,
  bangs: `
    <path d="M-46 -24 Q-28 -48 -2 -44 Q-10 -28 -24 -16 Q-38 -16 -46 -24z" fill="#2a2420" stroke="${INK}" stroke-width="1.5"/>
    <path d="M8 -28 Q22 -46 40 -34 Q32 -22 20 -16 Q10 -20 8 -28z" fill="#241e1c" stroke="${INK}" stroke-width="1.4"/>
    <path d="M-50 -8 Q-56 8 -46 18" fill="none" stroke="#2a2420" stroke-width="3.1" stroke-linecap="round"/>
    <path d="M48 -10 Q54 6 44 16" fill="none" stroke="#2a2420" stroke-width="2.9" stroke-linecap="round"/>
    <path d="M-18 -28 Q-8 -42 4 -30" fill="none" stroke="#3a342e" stroke-width="1.4"/>
  `,
  strands: [
    [[-50, -16], [-58, -30], [-50, -46]],
    [[40, -14], [52, -28], [44, -44]],
    [[-2, -46], [8, -60], [18, -50]],
  ],
  outfit: castTorso(35, 30, -74),
  outfitSvg: `
    <path d="M-12 -78 Q0 -70 12 -78 L10 -56 Q0 -62 -10 -56z" fill="#2a2420" stroke="${INK}" stroke-width="1.8"/>
    <path d="M-32 -74 L-10 -62 L-12 12 L-40 10 Q-44 -28 -32 -74z" fill="#efe6d6" stroke="${INK}" stroke-width="2.2"/>
    <path d="M32 -74 L10 -62 L12 12 L40 10 Q44 -28 32 -74z" fill="#efe6d6" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-28 -70 L-12 -58 L-8 -72" fill="#e4d8c4" stroke="${INK}" stroke-width="1.5"/>
    <path d="M28 -70 L12 -58 L8 -72" fill="#e4d8c4" stroke="${INK}" stroke-width="1.5"/>
    <path d="M-36 0 H36" stroke="#8a7a62" stroke-width="3.2"/>
    <rect x="-5" y="-3.5" width="10" height="7" rx="1.2" fill="#c4b48a" stroke="${INK}" stroke-width="1.2"/>
    <path d="M-28 -40 Q-22 -20 -26 -2" fill="none" stroke="#d8ccb8" stroke-width="1.4"/>
    <path d="M28 -38 Q22 -18 26 0" fill="none" stroke="#d8ccb8" stroke-width="1.4"/>
  `,
  neckSvg: "",
  hatSvg: "",
  eyewear: "none",
  eyewearSvg: "",
  brows: `<path d="M-40 -6 H-18" fill="none" stroke="${INK}" stroke-width="2.3" stroke-linecap="round"/><path d="M18 -6 H40" fill="none" stroke="${INK}" stroke-width="2.3" stroke-linecap="round"/>`,
  restFace: `<path d="M0 21 V28" fill="none" stroke="${INK}" stroke-width="1.7" stroke-linecap="round"/><path d="M-7 37 H7" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/>`,
  shoeSvg: shoeLoafer,
  pocketSvg: "",
  thumb: thumb(`
    <ellipse cx="80" cy="198" rx="28" ry="5" fill="#000" opacity=".12"/>
    <path d="M52 80 Q48 46 80 34 Q112 46 108 80 Q90 64 80 66 Q68 64 52 80z" fill="#2a2420"/>
    <ellipse cx="80" cy="88" rx="27" ry="29" fill="${SKIN}" stroke="${INK}" stroke-width="3.2"/>
    <path d="M58 84 H74" stroke="${INK}" stroke-width="2.4"/>
    <path d="M86 84 H102" stroke="${INK}" stroke-width="2.4"/>
    <ellipse cx="66" cy="90" rx="4.6" ry="3.4" fill="#3a342e"/><ellipse cx="94" cy="90" rx="4.6" ry="3.4" fill="#3a342e"/>
    <path d="M74 104 H86" stroke="${INK}" stroke-width="2"/>
    <path d="M50 118 Q80 132 110 118 L114 168 H46z" fill="#efe6d6" stroke="${INK}" stroke-width="2.8"/>
    <path d="M70 118 Q80 112 90 118" fill="#2a2420"/>
    <path d="M50 148 H110" stroke="#8a7a62" stroke-width="3"/>
    <path d="M62 168 v22 M98 168 v22" stroke="#2c2824" stroke-width="12" stroke-linecap="round"/>
    <path d="M52 190 h18 M90 190 h18" stroke="#2a2420" stroke-width="8" stroke-linecap="round"/>
  `),
};

export const CAST: Record<CastId, CastDef> = { ronin, kaito, sora, nyx, vesper, sumi };

export function isCastId(id: string | undefined | null): id is CastId {
  return !!id && (CAST_IDS as readonly string[]).includes(id);
}

export function findCast(id: string | undefined | null): CastDef | undefined {
  return isCastId(id) ? CAST[id] : undefined;
}

export function castThumb(id: CastId): string {
  return CAST[id].thumb;
}

export const DEFAULT_THUMB = thumb(`
  <ellipse cx="80" cy="198" rx="28" ry="5" fill="#000" opacity=".12"/>
  <path d="M50 78 Q46 42 80 30 Q114 42 110 78" fill="#1a1614"/>
  <ellipse cx="80" cy="88" rx="28" ry="30" fill="#f4c38a" stroke="${INK}" stroke-width="3.2"/>
  <circle cx="68" cy="88" r="4" fill="${INK}"/><circle cx="92" cy="88" r="4" fill="${INK}"/>
  <path d="M72 104 h16" stroke="${INK}" stroke-width="2.2"/>
  <path d="M56 122 h48 l4 40 H52z" fill="#f2efe8" stroke="${INK}" stroke-width="2.6"/>
`);
