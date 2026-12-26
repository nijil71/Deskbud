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
export function castTorso(shoulder: number, hem: number, top = -68): Pt[] {
  return [
    [-12, top + 4], [-shoulder + 16, top + 10], [-shoulder + 3, top + 20], [-shoulder, top + 30],
    [-shoulder + 1, -28],
    [-hem + 1, 4], [-hem, 12, 1], [hem, 12, 1], [hem - 1, 4],
    [shoulder - 1, -28], [shoulder, top + 30],
    [shoulder - 3, top + 20], [shoulder - 16, top + 10], [12, top + 4], [0, top + 10],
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
  return `<svg xmlns="http://www.w3.org/2000/svg" width="160" height="210" viewBox="0 0 160 210">${body}</svg>`;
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
  outfit: castTorso(36, 30, -58),
  outfitSvg: `
    <path d="M-12 -64 Q0 -58 12 -64 L11 -50 Q0 -46 -11 -50z" fill="#f3efe6" stroke="${INK}" stroke-width="1.8"/>
    <path d="M-14 -62 Q0 -54 14 -62 L16 -8 Q0 0 -16 -8z" fill="#f3efe6" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-6 -48 Q0 -40 8 -50" fill="none" stroke="#d8d0c4" stroke-width="1.4"/>
    <path d="M-5 -28 Q1 -22 7 -30" fill="none" stroke="#d8d0c4" stroke-width="1.3"/>
    <path d="M-4 -16 Q2 -12 6 -18" fill="none" stroke="#cfc6b8" stroke-width="1.2"/>
    <path d="M-14 -58 Q-28 -54 -36 -48 Q-42 -40 -42 -26 L-42 10 L-16 12 Z" fill="#2c2e34" stroke="${INK}" stroke-width="2.3" stroke-linejoin="round"/>
    <path d="M14 -58 Q28 -54 36 -48 Q42 -40 42 -26 L42 10 L16 12 Z" fill="#2c2e34" stroke="${INK}" stroke-width="2.3" stroke-linejoin="round"/>
    <path d="M-36 2 H-18 M18 2 H36" stroke="#c8c2b4" stroke-width="1.6"/>
    <path d="M-35 6 H-19 M19 6 H35" stroke="#c8c2b4" stroke-width="1.25"/>
    <path d="M-34 9.5 H-20 M20 9.5 H34" stroke="#c8c2b4" stroke-width="1.15"/>
    <path d="M-28 -50 Q-22 -28 -26 -8" fill="none" stroke="#1a1c22" stroke-width="1.45"/>
    <path d="M28 -48 Q22 -26 26 -6" fill="none" stroke="#1a1c22" stroke-width="1.45"/>
    <path d="M-34 -46 Q-24 -50 -16 -56" fill="#24262c" opacity=".55"/>
    <path d="M34 -46 Q24 -50 16 -56" fill="#24262c" opacity=".55"/>
  `,
  neckSvg: `
    <path d="M-20 -65 Q-28 -56 -14 -50 Q0 -46 14 -50 Q28 -56 20 -65 Q8 -60 -8 -60 Q-14 -62 -20 -65z" fill="#9b2f36" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-13 -52 Q-22 -20 -15 10 L-3 12 Q-7 -16 -3 -50z" fill="#8e2a32" stroke="${INK}" stroke-width="1.9"/>
    <path d="M5 -50 Q15 -18 9 12 L21 10 Q19 -16 11 -52z" fill="#8e2a32" stroke="${INK}" stroke-width="1.9"/>
    <path d="M-14 -4 h10 M11 -4 h10" stroke="#6e2028" stroke-width="1.3"/>
    <path d="M-13 0 h9 M12 0 h9" stroke="#6e2028" stroke-width="1.2"/>
    <path d="M-12 4 h8 M13 4 h8" stroke="#6e2028" stroke-width="1.1"/>
  `,
  hatSvg: "",
  eyewear: "none",
  eyewearSvg: "",
  brows: `<path d="M-40 -9 Q-28 -13 -18 -9" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/><path d="M18 -9 Q28 -13 40 -9" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/>`,
  restFace: `<path d="M-1 20 Q2 24 0 28" fill="none" stroke="${INK}" stroke-width="1.7" stroke-linecap="round"/><path d="M-7 37 H7" fill="none" stroke="${INK}" stroke-width="2.1" stroke-linecap="round"/>`,
  shoeSvg: shoeSneaker("#f4f1ea", "#2c2e34", "#1e2128"),
  pocketSvg: cargoPocket,
  thumb: thumb(`
    <ellipse cx="80" cy="200" rx="26" ry="4.5" fill="#000" opacity=".12"/>
    <path d="M64 168 v20 M96 168 v20" stroke="#1e2128" stroke-width="11" stroke-linecap="round"/>
    <path d="M52 192 h18 M90 192 h18" stroke="#f4f1ea" stroke-width="7" stroke-linecap="round"/>
    <path d="M52 128 Q48 118 58 114 Q70 122 80 120 Q90 122 102 114 Q112 118 108 128 L112 170 H48 Z" fill="#2c2e34" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <path d="M50 122 Q42 126 44 148 L48 166 Q54 168 56 160 L54 128 Q52 122 50 122z" fill="#2c2e34" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <path d="M110 122 Q118 126 116 148 L112 166 Q106 168 104 160 L106 128 Q108 122 110 122z" fill="#2c2e34" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <circle cx="50" cy="166" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <circle cx="110" cy="166" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <path d="M70 122 Q80 128 90 122 L88 158 Q80 162 72 158z" fill="#f3efe6" stroke="${INK}" stroke-width="1.6"/>
    <path d="M62 116 Q80 124 98 116 Q94 110 80 111 Q66 110 62 116z" fill="#9b2f36" stroke="${INK}" stroke-width="1.8"/>
    <path d="M70 122 L66 150 M90 122 L94 150" stroke="#8e2a32" stroke-width="5" stroke-linecap="round"/>
    <ellipse cx="80" cy="86" rx="28" ry="30" fill="${SKIN}" stroke="${INK}" stroke-width="2.6"/>
    <path d="M48 78 Q44 46 80 34 Q116 46 112 80 Q98 64 80 66 Q62 64 48 78z" fill="#1a1618" stroke="${INK}" stroke-width="2"/>
    <ellipse cx="82" cy="26" rx="12" ry="10" fill="#1a1618" stroke="${INK}" stroke-width="1.8"/>
    <path d="M56 82 Q66 74 76 82" fill="none" stroke="${INK}" stroke-width="2.2"/>
    <path d="M84 82 Q94 74 104 82" fill="none" stroke="${INK}" stroke-width="2.2"/>
    <ellipse cx="66" cy="86" rx="5.4" ry="4.6" fill="#3a3330"/><ellipse cx="94" cy="86" rx="5.4" ry="4.6" fill="#3a3330"/>
    <circle cx="67.4" cy="84.4" r="1.3" fill="#fff"/><circle cx="95.4" cy="84.4" r="1.3" fill="#fff"/>
    <path d="M74 100 H86" fill="none" stroke="${INK}" stroke-width="1.8" stroke-linecap="round"/>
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
  outfit: castTorso(36, 34, -56),
  outfitSvg: `
    <path d="M-28 -64 Q-36 -86 0 -92 Q36 -86 28 -64" fill="#e7dcc8" stroke="${INK}" stroke-width="2.3"/>
    <path d="M-18 -66 Q0 -56 18 -66 L16 -52 Q0 -48 -16 -52z" fill="#e7dcc8" stroke="${INK}" stroke-width="1.8"/>
    <path d="M-18 -62 Q0 -54 18 -62" fill="none" stroke="${INK}" stroke-width="1.9"/>
    <path d="M-8 -58 Q-10 -40 -7 -18" fill="none" stroke="#2a2c30" stroke-width="1.8"/>
    <path d="M8 -58 Q10 -40 7 -18" fill="none" stroke="#2a2c30" stroke-width="1.8"/>
    <circle cx="-7" cy="-16" r="1.8" fill="#2a2c30"/><circle cx="7" cy="-16" r="1.8" fill="#2a2c30"/>
    <path d="M-28 -6 H28 L27 11 H-27 Z" fill="#e4d8c4" stroke="${INK}" stroke-width="1.9"/>
    <path d="M-32 -44 Q-24 -26 -28 -8" fill="none" stroke="#d4c8b4" stroke-width="1.6"/>
    <path d="M32 -42 Q24 -24 28 -6" fill="none" stroke="#d4c8b4" stroke-width="1.6"/>
    <path d="M-30 -50 Q-18 -56 -8 -58 L-10 -48 Q-22 -46 -30 -42 Z" fill="#efe6d4"/>
    <path d="M30 -50 Q18 -56 8 -58 L10 -48 Q22 -46 30 -42 Z" fill="#efe6d4"/>
  `,
  neckSvg: `
    <path d="M-24 -62 Q-32 -56 -22 -50" fill="none" stroke="#2a2c30" stroke-width="5.2" stroke-linecap="round"/>
    <path d="M24 -62 Q32 -56 22 -50" fill="none" stroke="#2a2c30" stroke-width="5.2" stroke-linecap="round"/>
    <path d="M-22 -60 Q0 -50 22 -60" fill="none" stroke="#2a2c30" stroke-width="4.2" stroke-linecap="round"/>
    <ellipse cx="-26" cy="-56" rx="12" ry="13.5" fill="#2f3238" stroke="${INK}" stroke-width="2.1"/>
    <ellipse cx="26" cy="-56" rx="12" ry="13.5" fill="#2f3238" stroke="${INK}" stroke-width="2.1"/>
    <ellipse cx="-26" cy="-56" rx="5.8" ry="7.2" fill="#1c1e22"/>
    <ellipse cx="26" cy="-56" rx="5.8" ry="7.2" fill="#1c1e22"/>
    <path d="M-26 -62 Q-26 -54 -26 -50" stroke="#6a6e76" stroke-width="1.4"/>
    <path d="M26 -62 Q26 -54 26 -50" stroke="#6a6e76" stroke-width="1.4"/>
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
    <ellipse cx="80" cy="200" rx="26" ry="4.5" fill="#000" opacity=".12"/>
    <path d="M64 168 v20 M96 168 v20" stroke="#2a2c30" stroke-width="11" stroke-linecap="round"/>
    <path d="M50 192 h20 M90 192 h20" stroke="#efe8dc" stroke-width="7.5" stroke-linecap="round"/>
    <path d="M50 130 Q46 118 58 114 Q70 122 80 120 Q90 122 102 114 Q114 118 110 130 L114 170 H46 Z" fill="#efe6d4" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <path d="M48 122 Q40 128 42 150 L46 166 Q52 168 54 160 L52 128 Q50 122 48 122z" fill="#efe6d4" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <path d="M112 122 Q120 128 118 150 L114 166 Q108 168 106 160 L108 128 Q110 122 112 122z" fill="#efe6d4" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <circle cx="48" cy="166" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <circle cx="112" cy="166" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <path d="M58 148 H102 L100 164 H60 Z" fill="#e4d8c4" stroke="${INK}" stroke-width="1.6"/>
    <path d="M70 118 Q80 124 90 118" fill="none" stroke="${INK}" stroke-width="1.6"/>
    <path d="M58 112 Q50 116 54 124" fill="none" stroke="#2a2c30" stroke-width="3.2" stroke-linecap="round"/>
    <path d="M102 112 Q110 116 106 124" fill="none" stroke="#2a2c30" stroke-width="3.2" stroke-linecap="round"/>
    <path d="M60 114 Q80 122 100 114" fill="none" stroke="#2a2c30" stroke-width="2.6" stroke-linecap="round"/>
    <ellipse cx="56" cy="120" rx="8" ry="9" fill="#2f3238" stroke="${INK}" stroke-width="1.6"/>
    <ellipse cx="104" cy="120" rx="8" ry="9" fill="#2f3238" stroke="${INK}" stroke-width="1.6"/>
    <ellipse cx="80" cy="88" rx="27" ry="29" fill="${SKIN}" stroke="${INK}" stroke-width="2.6"/>
    <path d="M54 80 Q52 62 66 58 Q80 52 96 60 Q108 70 104 84" fill="#242228"/>
    <g transform="rotate(-12 80 48)">
      <path d="M40 54 Q44 24 80 20 Q116 24 120 54 Q98 44 80 46 Q62 44 40 54z" fill="#3a3d42" stroke="${INK}" stroke-width="2.2"/>
      <ellipse cx="80" cy="56" rx="44" ry="9" fill="#34373c" stroke="${INK}" stroke-width="2"/>
      <rect x="96" y="34" width="11" height="6.5" rx="1.1" fill="#c4b48a" stroke="${INK}" stroke-width="1"/>
    </g>
    <path d="M56 84 Q66 76 76 84" fill="none" stroke="${INK}" stroke-width="2.1"/>
    <path d="M84 84 Q94 76 104 84" fill="none" stroke="${INK}" stroke-width="2.1"/>
    <ellipse cx="66" cy="88" rx="5" ry="4.2" fill="#3d3834"/><ellipse cx="94" cy="88" rx="5" ry="4.2" fill="#3d3834"/>
    <circle cx="67.3" cy="86.4" r="1.2" fill="#fff"/><circle cx="95.3" cy="86.4" r="1.2" fill="#fff"/>
    <path d="M74 102 Q82 106 88 101" fill="none" stroke="${INK}" stroke-width="1.7"/>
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
    <path d="M-50 -34 C-46 -54 -32 -52 -28 -40 C-34 -28 -38 -16 -44 -8 C-52 -16 -54 -26 -50 -34z" fill="#ece8e0" stroke="${INK}" stroke-width="1.55" stroke-linejoin="round"/>
    <path d="M-30 -38 C-24 -60 -8 -56 -4 -42 C-12 -30 -16 -16 -20 -6 C-30 -14 -34 -26 -30 -38z" fill="#e8e4dc" stroke="${INK}" stroke-width="1.55" stroke-linejoin="round"/>
    <path d="M2 -36 C10 -58 26 -52 28 -40 C20 -28 16 -14 12 -4 C2 -12 -2 -24 2 -36z" fill="#ece8e0" stroke="${INK}" stroke-width="1.55" stroke-linejoin="round"/>
    <path d="M28 -32 C36 -50 50 -44 52 -32 C44 -22 40 -12 36 -4 C28 -12 24 -22 28 -32z" fill="#e4e0d8" stroke="${INK}" stroke-width="1.5" stroke-linejoin="round"/>
    <path d="M-54 -10 Q-60 8 -50 20" fill="none" stroke="#ece8e0" stroke-width="3.2" stroke-linecap="round"/>
    <path d="M52 -12 Q58 6 48 18" fill="none" stroke="#ece8e0" stroke-width="3" stroke-linecap="round"/>
  `,
  strands: [
    [[-60, -24], [-72, -42], [-64, -62]],
    [[50, -22], [64, -40], [56, -60]],
    [[-8, -58], [-2, -78], [10, -70]],
    [[18, -56], [26, -76], [36, -64]],
  ],
  outfit: castTorso(34, 28, -58),
  outfitSvg: `
    <path d="M-13 -66 Q0 -72 13 -66 L12 -54 Q0 -58 -12 -54z" fill="#141418" stroke="${INK}" stroke-width="2.1"/>
    <path d="M-9 -56 L9 -56 L8 11 L-8 11 Z" fill="#1c1c22" stroke="${INK}" stroke-width="1.7"/>
    <path d="M-8 -58 Q-22 -54 -30 -48 Q-38 -40 -38 -26 L-38 10 L-10 12 Z" fill="#1c1c22" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <path d="M8 -58 Q22 -54 30 -48 Q38 -40 38 -26 L38 10 L10 12 Z" fill="#1c1c22" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <path d="M-7 -54 L0 -48 L7 -54" fill="none" stroke="#c8c2b4" stroke-width="1.6"/>
    <circle cx="0" cy="-42" r="1.8" fill="#d8d2c6"/><circle cx="0" cy="-28" r="1.8" fill="#d8d2c6"/><circle cx="0" cy="-14" r="1.8" fill="#d8d2c6"/><circle cx="0" cy="0" r="1.8" fill="#d8d2c6"/>
    <path d="M-26 -48 Q-20 -28 -24 -8" fill="none" stroke="#2a2a32" stroke-width="1.4"/>
    <path d="M26 -46 Q20 -26 24 -6" fill="none" stroke="#2a2a32" stroke-width="1.4"/>
    <path d="M-28 -46 L-16 -54" stroke="#3a3a44" stroke-width="1.5" stroke-linecap="round"/>
    <path d="M28 -46 L16 -54" stroke="#3a3a44" stroke-width="1.5" stroke-linecap="round"/>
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
    <ellipse cx="80" cy="200" rx="26" ry="4.5" fill="#000" opacity=".12"/>
    <path d="M64 168 v20 M96 168 v20" stroke="#1a1a20" stroke-width="11" stroke-linecap="round"/>
    <path d="M52 192 h18 M90 192 h18" stroke="#1c1c22" stroke-width="7" stroke-linecap="round"/>
    <path d="M52 128 Q48 118 58 114 Q70 122 80 120 Q90 122 102 114 Q112 118 108 128 L112 170 H48 Z" fill="#1c1c22" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <path d="M50 122 Q42 126 44 148 L48 166 Q54 168 56 160 L54 128 Q52 122 50 122z" fill="#1c1c22" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <path d="M110 122 Q118 126 116 148 L112 166 Q106 168 104 160 L106 128 Q108 122 110 122z" fill="#1c1c22" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <circle cx="50" cy="166" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <circle cx="110" cy="166" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <path d="M70 114 Q80 108 90 114 L88 122 Q80 118 72 122z" fill="#141418" stroke="${INK}" stroke-width="1.6"/>
    <circle cx="80" cy="128" r="1.5" fill="#d8d2c6"/><circle cx="80" cy="138" r="1.5" fill="#d8d2c6"/><circle cx="80" cy="148" r="1.5" fill="#d8d2c6"/>
    <path d="M42 78 L34 62 L48 58 L40 42 L58 46 L54 28 L72 40 L80 22 L90 40 L108 28 L104 46 L122 42 L114 58 L128 62 L118 78 Q100 70 80 72 Q60 70 42 78z" fill="#ece8e0" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <ellipse cx="80" cy="88" rx="26" ry="28" fill="${SKIN}" stroke="${INK}" stroke-width="2.6"/>
    <path d="M56 78 Q60 68 70 72 Q66 82 60 88 Q54 84 56 78z" fill="#ece8e0" stroke="${INK}" stroke-width="1.3"/>
    <path d="M68 76 Q74 64 84 70 Q78 82 72 90 Q66 84 68 76z" fill="#e8e4dc" stroke="${INK}" stroke-width="1.3"/>
    <path d="M82 76 Q90 64 100 70 Q94 82 88 90 Q80 84 82 76z" fill="#ece8e0" stroke="${INK}" stroke-width="1.3"/>
    <path d="M98 78 Q106 68 114 74 Q108 84 102 90 Q96 84 98 78z" fill="#e4e0d8" stroke="${INK}" stroke-width="1.3"/>
    <path d="M58 86 Q66 78 74 86" fill="none" stroke="${INK}" stroke-width="2.1"/>
    <path d="M86 86 Q94 78 102 86" fill="none" stroke="${INK}" stroke-width="2.1"/>
    <ellipse cx="66" cy="90" rx="4.8" ry="4" fill="#4a5560"/><ellipse cx="94" cy="90" rx="4.8" ry="4" fill="#4a5560"/>
    <circle cx="67.2" cy="88.6" r="1.2" fill="#fff"/><circle cx="95.2" cy="88.6" r="1.2" fill="#fff"/>
    <path d="M74 104 Q82 108 88 103" fill="none" stroke="${INK}" stroke-width="1.7"/>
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
  outfit: castTorso(33, 27, -58),
  outfitSvg: `
    <path d="M-14 -66 Q0 -58 14 -66 L12 -50 Q0 -46 -12 -50 Z" fill="#141a24" stroke="${INK}" stroke-width="2"/>
    <path d="M-15 -62 L-7 -54 L7 -62 L13 -52 L-13 -50 Z" fill="#141a24" stroke="${INK}" stroke-width="1.8"/>
    <path d="M-2 -52 V12" stroke="#5ce1ff" stroke-width="1.7"/>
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
    <ellipse cx="80" cy="200" rx="26" ry="4.5" fill="#000" opacity=".12"/>
    <path d="M64 168 v20 M96 168 v20" stroke="#161c28" stroke-width="11" stroke-linecap="round"/>
    <path d="M52 192 h18 M90 192 h18" stroke="#dfe7ee" stroke-width="7" stroke-linecap="round"/>
    <path d="M52 128 Q48 118 58 114 Q70 122 80 120 Q90 122 102 114 Q112 118 108 128 L112 170 H48 Z" fill="#1a2230" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <path d="M50 122 Q42 126 44 148 L48 166 Q54 168 56 160 L54 128 Q52 122 50 122z" fill="#1a2230" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <path d="M110 122 Q118 126 116 148 L112 166 Q106 168 104 160 L106 128 Q108 122 110 122z" fill="#1a2230" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <circle cx="50" cy="166" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <circle cx="110" cy="166" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <path d="M70 114 L76 120 L86 114 L90 122 L70 124 Z" fill="#141a24" stroke="${INK}" stroke-width="1.5"/>
    <path d="M80 124 V166" stroke="#5ce1ff" stroke-width="1.5"/>
    <path d="M68 136 L92 148" stroke="#5ce1ff" stroke-width="1.6"/>
    <path d="M48 80 Q44 48 78 36 Q96 48 92 78 Q72 64 48 80z" fill="#1c1824"/>
    <path d="M78 38 Q116 44 112 86 Q96 70 78 74z" fill="#18141f" stroke="${INK}" stroke-width="1.8"/>
    <ellipse cx="80" cy="88" rx="26" ry="28" fill="${SKIN}" stroke="${INK}" stroke-width="2.6"/>
    <path d="M54 86 Q80 76 106 86 Q80 96 54 86z" fill="#5ce1ff" fill-opacity=".55" stroke="${INK}" stroke-width="1.8"/>
    <path d="M62 84 L74 80" stroke="#e8fbff" stroke-width="1.4"/>
    <path d="M74 102 H86" stroke="${INK}" stroke-width="1.7" stroke-linecap="round"/>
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
  outfit: castTorso(38, 34, -58),
  outfitSvg: `
    <path d="M-46 -46 Q-40 -58 -26 -60 Q0 -52 26 -60 Q40 -58 46 -46 L48 10 H-48 Z" fill="#3d3148" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <path d="M-14 -64 Q0 -58 14 -64 L12 -54 Q0 -50 -12 -54z" fill="#3d3148" stroke="${INK}" stroke-width="1.8"/>
    <path d="M-13 -62 Q0 -56 13 -62" fill="none" stroke="#c4a46a" stroke-width="1.8"/>
    <circle cx="0" cy="-58" r="3" fill="#c4a46a" stroke="${INK}" stroke-width="1.1"/>
    <path d="M-4 -58 Q0 -62 4 -58 Q0 -54 -4 -58z" fill="#efe6c8"/>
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
    <ellipse cx="80" cy="200" rx="26" ry="4.5" fill="#000" opacity=".12"/>
    <path d="M64 168 v20 M96 168 v20" stroke="#2a2430" stroke-width="11" stroke-linecap="round"/>
    <path d="M52 192 h18 M90 192 h18" stroke="#1c1c22" stroke-width="7" stroke-linecap="round"/>
    <path d="M48 130 Q44 118 56 114 Q70 124 80 122 Q90 124 104 114 Q116 118 112 130 L118 172 H42 Z" fill="#3d3148" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <path d="M48 122 Q40 126 42 150 L46 168 Q52 170 54 160 L52 128 Q50 122 48 122z" fill="#3d3148" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <path d="M112 122 Q120 126 118 150 L114 168 Q108 170 106 160 L108 128 Q110 122 112 122z" fill="#3d3148" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <circle cx="48" cy="168" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <circle cx="112" cy="168" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <path d="M68 116 Q80 122 92 116" fill="none" stroke="#c4a46a" stroke-width="1.6"/>
    <circle cx="80" cy="120" r="2.4" fill="#c4a46a" stroke="${INK}" stroke-width="1"/>
    <path d="M50 78 Q46 56 64 50 Q80 42 98 52 Q112 62 108 80" fill="#3a2a28"/>
    <ellipse cx="80" cy="90" rx="25" ry="27" fill="${SKIN}" stroke="${INK}" stroke-width="2.6"/>
    <path d="M78 18 L90 50 L68 50z" fill="#3a2a4a" stroke="${INK}" stroke-width="2"/>
    <path d="M38 54 Q80 42 122 54 Q100 64 80 62 Q60 64 38 54z" fill="#342644" stroke="${INK}" stroke-width="2"/>
    <path d="M62 48 Q80 44 98 48" fill="none" stroke="#c4a46a" stroke-width="2.4"/>
    <circle cx="68" cy="90" r="7.2" fill="none" stroke="${INK}" stroke-width="1.7"/>
    <circle cx="92" cy="90" r="7.2" fill="none" stroke="${INK}" stroke-width="1.7"/>
    <path d="M75 90 H85" stroke="${INK}" stroke-width="1.5"/>
    <ellipse cx="68" cy="90" rx="3" ry="2.6" fill="#4a3a48"/><ellipse cx="92" cy="90" rx="3" ry="2.6" fill="#4a3a48"/>
    <path d="M74 104 Q80 107 86 104" fill="none" stroke="${INK}" stroke-width="1.6"/>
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
  outfit: castTorso(34, 30, -56),
  outfitSvg: `
    <path d="M-12 -66 Q0 -59 12 -66 L11 -48 Q0 -44 -11 -48z" fill="#2a2420" stroke="${INK}" stroke-width="1.8"/>
    <path d="M-10 -50 Q0 -46 10 -50 L9 10 L-9 10 Z" fill="#efe6d6"/>
    <path d="M-10 -58 Q-24 -54 -32 -48 Q-40 -40 -40 -26 L-40 10 L-12 12 Z" fill="#efe6d6" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <path d="M10 -58 Q24 -54 32 -48 Q40 -40 40 -26 L40 10 L12 12 Z" fill="#efe6d6" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <path d="M-28 -50 L-14 -56 L-10 -62" fill="#e4d8c4" stroke="${INK}" stroke-width="1.5" stroke-linejoin="round"/>
    <path d="M28 -50 L14 -56 L10 -62" fill="#e4d8c4" stroke="${INK}" stroke-width="1.5" stroke-linejoin="round"/>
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
    <ellipse cx="80" cy="200" rx="26" ry="4.5" fill="#000" opacity=".12"/>
    <path d="M64 168 v20 M96 168 v20" stroke="#2c2824" stroke-width="11" stroke-linecap="round"/>
    <path d="M52 192 h18 M90 192 h18" stroke="#2a2420" stroke-width="7" stroke-linecap="round"/>
    <path d="M52 128 Q48 118 58 114 Q70 122 80 120 Q90 122 102 114 Q112 118 108 128 L112 170 H48 Z" fill="#efe6d6" stroke="${INK}" stroke-width="2.2" stroke-linejoin="round"/>
    <path d="M50 122 Q42 126 44 148 L48 166 Q54 168 56 160 L54 128 Q52 122 50 122z" fill="#efe6d6" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <path d="M110 122 Q118 126 116 148 L112 166 Q106 168 104 160 L106 128 Q108 122 110 122z" fill="#efe6d6" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/>
    <circle cx="50" cy="166" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <circle cx="110" cy="166" r="3.2" fill="${SKIN}" stroke="${INK}" stroke-width="1.4"/>
    <path d="M72 114 Q80 110 88 114 L86 122 Q80 119 74 122z" fill="#2a2420" stroke="${INK}" stroke-width="1.4"/>
    <path d="M64 116 L74 124 L70 114 M96 116 L86 124 L90 114" fill="#e4d8c4" stroke="${INK}" stroke-width="1.3"/>
    <path d="M52 148 H108" stroke="#8a7a62" stroke-width="2.6"/>
    <rect x="75" y="145" width="10" height="6" rx="1" fill="#c4b48a" stroke="${INK}" stroke-width="1"/>
    <path d="M50 76 Q46 44 80 34 Q114 44 110 76 Q94 60 80 62 Q66 60 50 76z" fill="#2a2420" stroke="${INK}" stroke-width="2"/>
    <ellipse cx="80" cy="88" rx="26" ry="28" fill="${SKIN}" stroke="${INK}" stroke-width="2.6"/>
    <path d="M58 84 H74" stroke="${INK}" stroke-width="2.1"/>
    <path d="M86 84 H102" stroke="${INK}" stroke-width="2.1"/>
    <ellipse cx="66" cy="90" rx="4.4" ry="3.4" fill="#3a342e"/><ellipse cx="94" cy="90" rx="4.4" ry="3.4" fill="#3a342e"/>
    <path d="M74 104 H86" stroke="${INK}" stroke-width="1.8" stroke-linecap="round"/>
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
