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
  shoeSvg: string;
  pocketSvg: string;
  thumb: string;
}

const INK = "#1a1614";
const SKIN = "#f3d7c4";
const PAPER = "#f7f1e6";

/** Slightly sculpted anime head: fuller cheeks, a quieter chin, same overall size as Default. */
export const HEAD_ANIME: Pt[] = [
  [-60, 2], [-58, -16], [-50, -34], [-34, -48], [-12, -56], [12, -57], [34, -50],
  [50, -36], [60, -16], [62, 4], [56, 24], [42, 42], [22, 54], [2, 58],
  [-18, 54], [-38, 42], [-52, 24],
];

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
  <path d="M4.2 6.5 h11.5 v12.2 h-11.5z" fill="#2a2e36" stroke="${INK}" stroke-width="1.35"/>
  <path d="M4.2 9.2 h11.5" stroke="${INK}" stroke-width="1.15"/>
  <path d="M8.4 9.2 v2.2" stroke="${INK}" stroke-width="1.1"/>
`;

const oliveStrap = `
  <path d="M6.5 8.2 h4.2 v16.5 h-4.2z" fill="#6b7348" stroke="${INK}" stroke-width="1.2"/>
  <path d="M6.2 16.4 h4.8 v3.2 h-4.8z" fill="#3a3d42" stroke="${INK}" stroke-width="1.05"/>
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
    <path d="M-54 -22 Q-48 -52 -18 -58 Q-6 -28 -18 6 Q-38 10 -54 -22z" fill="#1a1618" stroke="${INK}" stroke-width="1.7"/>
    <path d="M-20 -26 Q-6 -60 20 -54 Q16 -22 4 8 Q-12 6 -20 -26z" fill="#161418" stroke="${INK}" stroke-width="1.6"/>
    <path d="M14 -22 Q28 -54 52 -40 Q44 -8 26 10 Q14 2 14 -22z" fill="#1a1618" stroke="${INK}" stroke-width="1.6"/>
    <path d="M-56 0 Q-68 22 -52 34" fill="none" stroke="#1a1618" stroke-width="7" stroke-linecap="round"/>
    <path d="M52 -2 Q66 20 50 34" fill="none" stroke="#1a1618" stroke-width="6.6" stroke-linecap="round"/>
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
  outfit: [[-40, -48], [40, -48], [46, -18], [44, 12], [0, 16], [-44, 12], [-46, -18]],
  outfitSvg: `
    <path d="M-16 -46 Q0 -36 16 -46 L18 -4 Q0 4 -18 -4z" fill="#f3efe6" stroke="${INK}" stroke-width="2.3"/>
    <path d="M-7 -26 Q0 -20 8 -28" fill="none" stroke="#d8d0c4" stroke-width="1.4"/>
    <path d="M-5 -14 Q1 -10 7 -16" fill="none" stroke="#d8d0c4" stroke-width="1.3"/>
    <path d="M-40 -46 L-16 -42 L-18 12 L-44 10 Q-48 -16 -40 -46z" fill="#2c2e34" stroke="${INK}" stroke-width="2.4"/>
    <path d="M40 -46 L16 -42 L18 12 L44 10 Q48 -16 40 -46z" fill="#2c2e34" stroke="${INK}" stroke-width="2.4"/>
    <path d="M-38 -4 H-20 M20 -4 H38" stroke="#c8c2b4" stroke-width="1.7"/>
    <path d="M-37 0 H-21 M21 0 H37" stroke="#c8c2b4" stroke-width="1.3"/>
    <path d="M-36 4 H-22 M22 4 H36" stroke="#c8c2b4" stroke-width="1.2"/>
    <path d="M-30 -28 Q-24 -14 -28 -2" fill="none" stroke="#1a1c22" stroke-width="1.5"/>
    <path d="M30 -26 Q24 -12 28 0" fill="none" stroke="#1a1c22" stroke-width="1.5"/>
  `,
  neckSvg: `
    <path d="M-26 -50 Q-32 -32 -20 -24 Q0 -16 20 -24 Q32 -32 26 -50 Q10 -40 -10 -40 Q-20 -42 -26 -50z" fill="#9b2f36" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-18 -26 Q-26 2 -20 22 L-8 24 Q-12 2 -8 -24z" fill="#8e2a32" stroke="${INK}" stroke-width="1.9"/>
    <path d="M10 -24 Q18 4 14 24 L24 22 Q22 2 16 -26z" fill="#8e2a32" stroke="${INK}" stroke-width="1.9"/>
    <path d="M-19 16 h10 M15 16 h9" stroke="#6e2028" stroke-width="1.3"/>
    <path d="M-18 20 h9 M16 20 h8" stroke="#6e2028" stroke-width="1.2"/>
  `,
  hatSvg: "",
  eyewear: "none",
  eyewearSvg: "",
  brows: `<path d="M-40 -8 Q-28 -14 -18 -8" fill="none" stroke="${INK}" stroke-width="2.3" stroke-linecap="round"/><path d="M18 -8 Q28 -14 40 -8" fill="none" stroke="${INK}" stroke-width="2.3" stroke-linecap="round"/>`,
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
    <path d="M-50 -18 Q-42 -46 -12 -50 Q-8 -22 -22 8 Q-40 10 -50 -18z" fill="#242228" stroke="${INK}" stroke-width="1.6"/>
    <path d="M-12 -20 Q4 -52 30 -42 Q22 -14 8 10 Q-6 6 -12 -20z" fill="#201e24" stroke="${INK}" stroke-width="1.5"/>
    <path d="M20 -16 Q36 -42 54 -28 Q46 -4 30 12 Q20 4 20 -16z" fill="#242228" stroke="${INK}" stroke-width="1.5"/>
    <path d="M-54 2 Q-66 22 -50 34" fill="none" stroke="#242228" stroke-width="6.4" stroke-linecap="round"/>
    <path d="M50 0 Q62 20 48 32" fill="none" stroke="#242228" stroke-width="6" stroke-linecap="round"/>
  `,
  strands: [
    [[-52, -18], [-60, -32], [-54, -48]],
    [[40, -16], [52, -30], [46, -46]],
    [[-6, -46], [2, -60], [12, -52]],
  ],
  outfit: [[-42, -48], [42, -48], [48, -16], [46, 14], [0, 18], [-46, 14], [-48, -16]],
  outfitSvg: `
    <path d="M-32 -46 Q-38 -68 0 -74 Q38 -68 32 -46" fill="#e7dcc8" stroke="${INK}" stroke-width="2.3"/>
    <path d="M-20 -44 Q0 -28 20 -44" fill="none" stroke="${INK}" stroke-width="1.9"/>
    <path d="M-8 -42 Q-9 -20 -7 -4" fill="none" stroke="#2a2c30" stroke-width="1.8"/>
    <path d="M8 -42 Q9 -20 7 -4" fill="none" stroke="#2a2c30" stroke-width="1.8"/>
    <circle cx="-7" cy="-2" r="1.8" fill="#2a2c30"/><circle cx="7" cy="-2" r="1.8" fill="#2a2c30"/>
    <path d="M-26 -4 Q0 8 26 -4 L24 12 Q0 18 -24 12z" fill="#e4d8c4" stroke="${INK}" stroke-width="1.9"/>
    <path d="M-34 -26 Q-26 -12 -30 2" fill="none" stroke="#d4c8b4" stroke-width="1.6"/>
    <path d="M34 -24 Q26 -10 30 2" fill="none" stroke="#d4c8b4" stroke-width="1.6"/>
    <path d="M-40 -2 H-24 M24 -2 H40" stroke="#d8ccb8" stroke-width="2.4"/>
  `,
  neckSvg: `
    <path d="M-30 -38 Q-36 -20 -20 -16" fill="none" stroke="#2a2c30" stroke-width="6" stroke-linecap="round"/>
    <path d="M30 -38 Q36 -20 20 -16" fill="none" stroke="#2a2c30" stroke-width="6" stroke-linecap="round"/>
    <ellipse cx="-28" cy="-26" rx="10" ry="12" fill="#3a3d42" stroke="${INK}" stroke-width="1.9"/>
    <ellipse cx="28" cy="-26" rx="10" ry="12" fill="#3a3d42" stroke="${INK}" stroke-width="1.9"/>
    <ellipse cx="-28" cy="-26" rx="5" ry="6.4" fill="#1c1e22"/>
    <ellipse cx="28" cy="-26" rx="5" ry="6.4" fill="#1c1e22"/>
    <path d="M-18 -34 Q0 -26 18 -34" fill="none" stroke="#2a2c30" stroke-width="3.4"/>
  `,
  hatSvg: `
    <g transform="rotate(-14) translate(0,-8)">
      <path d="M-70 -8 Q-66 -58 0 -66 Q66 -58 70 -8 Q44 -22 0 -20 Q-44 -22 -70 -8z" fill="#3a3d42" stroke="${INK}" stroke-width="2.5"/>
      <ellipse cx="0" cy="-4" rx="82" ry="16" fill="#34373c" stroke="${INK}" stroke-width="2.4"/>
      <path d="M-56 -10 Q0 -22 56 -10" fill="none" stroke="#2a2c30" stroke-width="1.5" stroke-dasharray="3.2 2.4"/>
      <rect x="30" y="-42" width="18" height="9" rx="1.6" fill="#c4b48a" stroke="${INK}" stroke-width="1.3"/>
    </g>
  `,
  eyewear: "none",
  eyewearSvg: "",
  brows: `<path d="M-40 -7 Q-28 -12 -18 -8" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/><path d="M18 -8 Q28 -13 40 -7" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/>`,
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
    [-68, 6], [-76, -14], [-84, -34], [-74, -54], [-78, -72], [-54, -78],
    [-44, -96], [-22, -86], [-10, -104], [10, -90], [22, -106], [40, -86],
    [58, -94], [62, -72], [78, -62], [74, -40], [82, -18], [72, 2],
    [68, 10], [52, -14], [36, -28], [16, -38], [-2, -36], [-20, -40],
    [-38, -30], [-52, -16], [-60, 0],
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
    <path d="M-64 4 Q-82 -24 -70 -56 Q-48 -88 -8 -98 Q34 -96 64 -64 Q82 -32 68 6 Q50 -22 16 -20 Q-20 -18 -64 4z" fill="#e4e0d8" stroke="${INK}" stroke-width="2.3"/>
  `,
  bangs: `
    <path d="M-52 -28 Q-44 -52 -16 -56 Q-10 -34 -22 -12 Q-40 -10 -52 -28z" fill="#ece8e0" stroke="${INK}" stroke-width="1.6"/>
    <path d="M-16 -30 Q-2 -58 18 -52 Q14 -30 4 -10 Q-10 -12 -16 -30z" fill="#e6e2da" stroke="${INK}" stroke-width="1.5"/>
    <path d="M16 -28 Q30 -52 52 -38 Q44 -14 28 -8 Q18 -14 16 -28z" fill="#ece8e0" stroke="${INK}" stroke-width="1.5"/>
    <path d="M-60 2 Q-72 22 -54 34" fill="none" stroke="#ece8e0" stroke-width="6.4" stroke-linecap="round"/>
    <path d="M56 -2 Q68 18 52 32" fill="none" stroke="#ece8e0" stroke-width="6" stroke-linecap="round"/>
    <path d="M-28 -28 Q-20 -46 -10 -32" fill="none" stroke="#c8c2b4" stroke-width="1.4"/>
    <path d="M18 -26 Q28 -44 36 -28" fill="none" stroke="#c8c2b4" stroke-width="1.4"/>
  `,
  strands: [
    [[-60, -24], [-72, -42], [-64, -62]],
    [[50, -22], [64, -40], [56, -60]],
    [[-8, -58], [-2, -78], [10, -70]],
    [[18, -56], [26, -76], [36, -64]],
  ],
  outfit: [[-34, -48], [34, -48], [40, -20], [38, 8], [0, 12], [-38, 8], [-40, -20]],
  outfitSvg: `
    <path d="M-16 -48 Q0 -58 16 -48 L14 -36 Q0 -42 -14 -36z" fill="#141418" stroke="${INK}" stroke-width="2"/>
    <path d="M-28 -44 L-8 -36 L-10 8 L-36 6 Q-40 -18 -28 -44z" fill="#1c1c22" stroke="${INK}" stroke-width="2.2"/>
    <path d="M28 -44 L8 -36 L10 8 L36 6 Q40 -18 28 -44z" fill="#1c1c22" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-8 -34 L0 -26 L8 -34" fill="none" stroke="#c8c2b4" stroke-width="1.5"/>
    <circle cx="0" cy="-18" r="1.7" fill="#c8c2b4"/><circle cx="0" cy="-8" r="1.7" fill="#c8c2b4"/><circle cx="0" cy="2" r="1.7" fill="#c8c2b4"/>
    <path d="M-26 -24 Q-20 -12 -24 -2" fill="none" stroke="#2a2a32" stroke-width="1.4"/>
    <path d="M26 -22 Q20 -10 24 0" fill="none" stroke="#2a2a32" stroke-width="1.4"/>
  `,
  neckSvg: "",
  hatSvg: "",
  eyewear: "none",
  eyewearSvg: "",
  brows: `<path d="M-40 -9 Q-28 -15 -17 -9" fill="none" stroke="${INK}" stroke-width="2.4" stroke-linecap="round"/><path d="M17 -9 Q28 -15 40 -9" fill="none" stroke="${INK}" stroke-width="2.4" stroke-linecap="round"/>`,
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
    [-72, 18], [-78, -4], [-84, -24], [-72, -44], [-76, -62], [-52, -68],
    [-38, -80], [-12, -74], [8, -82], [32, -68], [54, -72], [66, -50],
    [78, -28], [68, -6], [74, 16], [56, 8], [46, -14], [28, -28],
    [8, -34], [-12, -30], [-32, -22], [-48, -8], [-60, 8], [-66, 20],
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
    <path d="M-66 16 Q-78 -10 -66 -42 Q-46 -70 -8 -76 Q30 -74 58 -48 Q74 -20 62 18 Q48 -8 16 -10 Q-20 -8 -48 8 Q-60 16 -66 16z" fill="#1c1824" stroke="${INK}" stroke-width="2.3"/>
    <path d="M-58 10 Q-70 36 -52 48" fill="none" stroke="#1c1824" stroke-width="8" stroke-linecap="round"/>
  `,
  bangs: `
    <path d="M-54 -8 Q-48 -44 -10 -48 Q-18 -18 -36 0 Q-48 -2 -54 -8z" fill="#1c1824"/>
    <path d="M-6 -14 Q10 -46 40 -36 Q28 -12 12 0 Q2 -4 -6 -14z" fill="#18141f"/>
    <path d="M28 -8 Q46 -28 58 -10 Q50 10 36 16 Q30 4 28 -8z" fill="#1c1824"/>
    <path d="M-60 4 Q-68 24 -52 34" fill="none" stroke="#1c1824" stroke-width="6" stroke-linecap="round"/>
  `,
  strands: [
    [[-56, -16], [-66, -30], [-58, -48]],
    [[42, -14], [56, -28], [48, -44]],
    [[-4, -48], [6, -62], [16, -52]],
  ],
  outfit: [[-34, -48], [34, -48], [40, -20], [36, 8], [0, 12], [-36, 8], [-40, -20]],
  outfitSvg: `
    <path d="M-14 -48 Q0 -56 14 -48 L12 -34 Q0 -40 -12 -34z" fill="#141a24" stroke="${INK}" stroke-width="2"/>
    <path d="M0 -34 V8" stroke="#5ce1ff" stroke-width="1.6"/>
    <path d="M-30 -40 L-18 -36" stroke="#3a4658" stroke-width="2.2"/>
    <path d="M30 -40 L18 -36" stroke="#3a4658" stroke-width="2.2"/>
    <path d="M-28 -22 H-16 M16 -22 H28" stroke="#2c3848" stroke-width="1.5"/>
    <path d="M-26 -8 Q-20 0 -24 8" fill="none" stroke="#243044" stroke-width="1.4"/>
    <path d="M26 -6 Q20 2 24 8" fill="none" stroke="#243044" stroke-width="1.4"/>
    <rect x="-22" y="-16" width="8" height="3" rx="1" fill="#5ce1ff" opacity=".8"/>
  `,
  neckSvg: "",
  hatSvg: "",
  eyewear: "visor",
  eyewearSvg: `
    <path d="M-46 0 Q-40 -12 0 -14 Q40 -12 46 0 Q40 12 0 14 Q-40 12 -46 0z" fill="#5ce1ff" fill-opacity=".42" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-34 -4 L-18 -8 M8 -8 L28 -3" stroke="#e8fbff" stroke-width="1.6" stroke-linecap="round" opacity=".9"/>
  `,
  brows: `<path d="M-40 -8 Q-28 -13 -18 -8" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/><path d="M18 -8 Q28 -13 40 -8" fill="none" stroke="${INK}" stroke-width="2.2" stroke-linecap="round"/>`,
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
    <path d="M-54 0 Q-64 22 -48 32" fill="none" stroke="#3a2a28" stroke-width="5.5" stroke-linecap="round"/>
    <path d="M50 -2 Q62 20 46 32" fill="none" stroke="#3a2a28" stroke-width="5.2" stroke-linecap="round"/>
  `,
  strands: [
    [[-54, -14], [-64, -28], [-56, -46]],
    [[44, -12], [58, -26], [50, -44]],
    [[-8, -46], [0, -60], [12, -52]],
  ],
  outfit: [[-40, -46], [40, -46], [46, -16], [42, 10], [0, 14], [-42, 10], [-46, -16]],
  outfitSvg: `
    <path d="M-40 -42 Q0 -28 40 -42 L46 -8 Q0 6 -46 -8z" fill="#3d3148" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-12 -40 Q0 -32 12 -40" fill="none" stroke="#c4a46a" stroke-width="1.8"/>
    <circle cx="0" cy="-34" r="2.4" fill="#c4a46a" stroke="${INK}" stroke-width="1.1"/>
    <path d="M-16 -28 Q0 -18 16 -28 L14 6 Q0 10 -14 6z" fill="#4a3d56" stroke="${INK}" stroke-width="1.7"/>
    <path d="M-30 -20 Q-24 -8 -28 4" fill="none" stroke="#2e2438" stroke-width="1.4"/>
    <path d="M30 -18 Q24 -6 28 4" fill="none" stroke="#2e2438" stroke-width="1.4"/>
  `,
  neckSvg: "",
  hatSvg: `
    <g transform="rotate(-10) translate(0,-6)">
      <path d="M-6 -128 Q14 -96 8 -48 L-22 -46 Q-8 -96 -6 -128z" fill="#3a2a4a" stroke="${INK}" stroke-width="2.3"/>
      <path d="M-78 -40 Q0 -58 78 -40 Q52 -26 0 -30 Q-52 -26 -78 -40z" fill="#342644" stroke="${INK}" stroke-width="2.3"/>
      <path d="M-28 -52 H28" stroke="#c4a46a" stroke-width="3.6"/>
      <rect x="-6" y="-57" width="12" height="10" rx="1.5" fill="#c4a46a" stroke="${INK}" stroke-width="1.3"/>
    </g>
  `,
  eyewear: "specs",
  eyewearSvg: `
    <circle cx="-28" cy="4" r="13" fill="none" stroke="${INK}" stroke-width="2.2"/>
    <circle cx="28" cy="4" r="13" fill="none" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-15 4 H15" stroke="${INK}" stroke-width="2"/>
    <path d="M-41 2 L-52 0 M41 2 L52 0" stroke="${INK}" stroke-width="2"/>
  `,
  brows: `<path d="M-40 -8 Q-28 -13 -18 -8" fill="none" stroke="${INK}" stroke-width="2.1" stroke-linecap="round"/><path d="M18 -8 Q28 -13 40 -8" fill="none" stroke="${INK}" stroke-width="2.1" stroke-linecap="round"/>`,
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
    <path d="M-46 -14 Q-28 -46 6 -44 Q-4 -18 -22 -4 Q-36 -4 -46 -14z" fill="#2a2420"/>
    <path d="M4 -16 Q22 -44 44 -32 Q34 -10 18 0 Q8 -6 4 -16z" fill="#241e1c"/>
    <path d="M-52 -2 Q-60 16 -46 26" fill="none" stroke="#2a2420" stroke-width="5.2" stroke-linecap="round"/>
    <path d="M48 -4 Q58 14 44 26" fill="none" stroke="#2a2420" stroke-width="4.8" stroke-linecap="round"/>
  `,
  strands: [
    [[-50, -16], [-58, -30], [-50, -46]],
    [[40, -14], [52, -28], [44, -44]],
    [[-2, -46], [8, -60], [18, -50]],
  ],
  outfit: [[-38, -46], [38, -46], [44, -18], [40, 10], [0, 14], [-40, 10], [-44, -18]],
  outfitSvg: `
    <path d="M-12 -46 Q0 -40 12 -46 L10 -28 Q0 -32 -10 -28z" fill="#2a2420" stroke="${INK}" stroke-width="1.8"/>
    <path d="M-30 -42 L-10 -34 L-12 8 L-38 6 Q-42 -16 -30 -42z" fill="#efe6d6" stroke="${INK}" stroke-width="2.2"/>
    <path d="M30 -42 L10 -34 L12 8 L38 6 Q42 -16 30 -42z" fill="#efe6d6" stroke="${INK}" stroke-width="2.2"/>
    <path d="M-36 0 H36" stroke="#8a7a62" stroke-width="3.2"/>
    <rect x="-5" y="-3" width="10" height="7" rx="1.2" fill="#c4b48a" stroke="${INK}" stroke-width="1.2"/>
    <path d="M-28 -24 Q-22 -12 -26 -2" fill="none" stroke="#d8ccb8" stroke-width="1.4"/>
    <path d="M28 -22 Q22 -10 26 0" fill="none" stroke="#d8ccb8" stroke-width="1.4"/>
  `,
  neckSvg: "",
  hatSvg: "",
  eyewear: "none",
  eyewearSvg: "",
  brows: `<path d="M-40 -6 H-18" fill="none" stroke="${INK}" stroke-width="2.4" stroke-linecap="round"/><path d="M18 -6 H40" fill="none" stroke="${INK}" stroke-width="2.4" stroke-linecap="round"/>`,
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
