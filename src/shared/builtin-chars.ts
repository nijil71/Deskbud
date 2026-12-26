// Built-in manga / indie-ink characters. Original art, same sprite states as user packs.
import type { CharacterPack, CharAsset, CharState } from "./characters.ts";

const INK = "#1a1614";
const PAPER = "#f6f0e4";

function svg(body: string): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 200"><ellipse cx="80" cy="190" rx="32" ry="6.5" fill="#000" opacity=".14"/>${body}</svg>`;
}

function asset(markup: string): CharAsset {
  return { kind: "svg", mime: "image/svg+xml", src: markup };
}

function pack(id: string, name: string, draw: (k: CharState) => string): CharacterPack {
  const states: CharacterPack["states"] = {};
  for (const k of ["idle", "walk", "working", "happy", "sleep", "alert"] as CharState[]) {
    states[k] = asset(draw(k));
  }
  return { id, name, author: "Deskbud", version: "1.0.0", scale: 1.45, flipOnLeft: true, pixelated: false, states };
}

const spark = `<path d="M126 42 l2.6 6.2 6.4.8-6.2 2.8-2.8 6.2-2.8-6.2-6.2-2.8 6.4-.8z" fill="${INK}"/>`;
const sweat = `<path d="M120 56 q5.5 9 0 14.5 q-5.5-5.5 0-14.5z" fill="#8ec4ea" stroke="${INK}" stroke-width="1.5"/>`;
const bang = `<path d="M128 36 v16" stroke="${INK}" stroke-width="3.2" stroke-linecap="round"/><circle cx="128" cy="60" r="2.1" fill="${INK}"/>`;
const zzz = `<path d="M116 40 h11 l-11 11 h11" fill="none" stroke="${INK}" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"/>`;

function legs(kind: CharState, y = 152): string {
  if (kind === "walk") {
    return `<path d="M70 ${y} l-10 26 M90 ${y} l12 24" fill="none" stroke="${INK}" stroke-width="5" stroke-linecap="round"/>`;
  }
  return `<path d="M72 ${y} v26 M88 ${y} v26" fill="none" stroke="${INK}" stroke-width="5" stroke-linecap="round"/>`;
}

function ronin(kind: CharState): string {
  const eyes = kind === "sleep"
    ? `<path d="M64 80 h14 M86 80 h14" stroke="${INK}" stroke-width="2.6" stroke-linecap="round"/>`
    : kind === "alert"
      ? `<circle cx="71" cy="79" r="4.4" fill="${INK}"/><circle cx="93" cy="79" r="4.4" fill="${INK}"/>`
      : `<path d="M63 77 h15 M86 77 h15" stroke="${INK}" stroke-width="2.7" stroke-linecap="round"/><circle cx="71" cy="80" r="2.2" fill="${INK}"/><circle cx="93" cy="80" r="2.2" fill="${INK}"/>`;
  const mouth = kind === "happy"
    ? `<path d="M72 93 q8 6 16 0" fill="none" stroke="${INK}" stroke-width="2.4"/>`
    : kind === "alert"
      ? `<circle cx="80" cy="94" r="2.8" fill="${INK}"/>`
      : `<path d="M73 93 h14" stroke="${INK}" stroke-width="2.3" stroke-linecap="round"/>`;
  return svg(`
    <path d="M56 54 q6-30 24-32 q22 2 26 30 q-10-12-24-10 q-16 1-26 12z" fill="${INK}"/>
    <path d="M98 38 q16 8 14 26" fill="none" stroke="${INK}" stroke-width="4.2" stroke-linecap="round"/>
    <ellipse cx="80" cy="80" rx="27" ry="29" fill="${PAPER}" stroke="${INK}" stroke-width="3.3"/>
    ${eyes}${mouth}
    <path d="M50 108 q30 12 60 0 l7 44 H43z" fill="#2a3140" stroke="${INK}" stroke-width="3.1" stroke-linejoin="round"/>
    <path d="M46 112 q-12 16 4 28" fill="none" stroke="#c45448" stroke-width="5.2" stroke-linecap="round"/>
    <path d="M108 120 h16" stroke="${INK}" stroke-width="3" stroke-linecap="round"/>
    ${legs(kind)}
    ${kind === "happy" ? spark : ""}${kind === "sleep" ? zzz : ""}${kind === "alert" ? bang + sweat : ""}${kind === "working" ? sweat : ""}
  `);
}

function kaito(kind: CharState): string {
  const mouth = kind === "happy" || kind === "alert"
    ? `<path d="M68 94 q12 9 24 0" fill="none" stroke="${INK}" stroke-width="2.5"/>`
    : kind === "sleep"
      ? `<path d="M74 94 h12" stroke="${INK}" stroke-width="2.3"/>`
      : `<path d="M73 94 h14" stroke="${INK}" stroke-width="2.3" stroke-linecap="round"/>`;
  return svg(`
    <path d="M48 60 L56 20 L70 48 L80 14 L90 48 L106 18 L112 60 Z" fill="#ece8e0" stroke="${INK}" stroke-width="2.8" stroke-linejoin="round"/>
    <ellipse cx="80" cy="82" rx="26" ry="28" fill="${PAPER}" stroke="${INK}" stroke-width="3.3"/>
    <path d="M54 76 h52" stroke="${INK}" stroke-width="7.2" stroke-linecap="round"/>
    ${kind === "sleep" ? `<path d="M62 80 h14 M86 80 h14" stroke="${PAPER}" stroke-width="2.2"/>` : ""}
    ${mouth}
    <path d="M52 110 h56 l6 42 H46z" fill="#1b1a22" stroke="${INK}" stroke-width="3.1"/>
    <path d="M68 110 v16 h24 v-16" fill="#26242e" stroke="${INK}" stroke-width="2.3"/>
    ${legs(kind)}
    ${kind === "happy" ? spark + `<path d="M38 68 l-10-8 M122 68 l10-8" stroke="${INK}" stroke-width="2.3" stroke-linecap="round"/>` : ""}
    ${kind === "sleep" ? zzz : ""}${kind === "alert" ? bang : ""}${kind === "working" ? sweat : ""}
  `);
}

function sora(kind: CharState): string {
  const eyes = kind === "sleep"
    ? `<path d="M64 84 h14 M86 84 h14" stroke="${INK}" stroke-width="2.6" stroke-linecap="round"/>`
    : `<circle cx="71" cy="83" r="3" fill="${INK}"/><circle cx="93" cy="83" r="3" fill="${INK}"/>`;
  const mouth = kind === "happy"
    ? `<path d="M72 96 q8 5 16 0" fill="none" stroke="${INK}" stroke-width="2.4"/>`
    : `<path d="M73 96 h14" stroke="${INK}" stroke-width="2.3" stroke-linecap="round"/>`;
  return svg(`
    <path d="M48 72 q6-34 32-36 q28 2 32 36 q-8-8-32-8 q-22 0-32 8z" fill="#3c4a38" stroke="${INK}" stroke-width="3"/>
    <ellipse cx="80" cy="84" rx="25" ry="27" fill="${PAPER}" stroke="${INK}" stroke-width="3.3"/>
    ${eyes}${mouth}
    <path d="M46 112 q34 16 68 0 l3 42 H43z" fill="#d7c4a0" stroke="${INK}" stroke-width="3.1"/>
    <path d="M58 128 h44" stroke="${INK}" stroke-width="2"/>
    <circle cx="57" cy="120" r="8" fill="none" stroke="${INK}" stroke-width="3"/>
    <circle cx="103" cy="120" r="8" fill="none" stroke="${INK}" stroke-width="3"/>
    <path d="M65 120 h30" stroke="${INK}" stroke-width="3"/>
    ${legs(kind, 154)}
    ${kind === "happy" ? spark : ""}${kind === "sleep" ? zzz : ""}${kind === "alert" ? bang : ""}${kind === "working" ? sweat : ""}
  `);
}

function nyx(kind: CharState): string {
  const visor = kind === "sleep" ? "#3a4458" : kind === "alert" ? "#ff6d6d" : kind === "happy" ? "#7ef0c8" : "#5ce1ff";
  return svg(`
    <path d="M52 80 q-4-36 20-42 q10 16 8 38" fill="${INK}"/>
    <path d="M78 40 q30 4 30 40 q-16-8-30-4z" fill="#2a2438" stroke="${INK}" stroke-width="2.5"/>
    <ellipse cx="80" cy="84" rx="25" ry="27" fill="${PAPER}" stroke="${INK}" stroke-width="3.3"/>
    <rect x="54" y="74" width="52" height="16" rx="6" fill="${visor}" stroke="${INK}" stroke-width="2.5"/>
    <path d="M54 112 h52 l8 42 H46z" fill="#1a2230" stroke="${INK}" stroke-width="3.1"/>
    <path d="M68 112 v18 h24 v-18" fill="#243044" stroke="${INK}" stroke-width="2.2"/>
    ${legs(kind, 154)}
    ${kind === "happy" ? spark : ""}${kind === "sleep" ? zzz : ""}${kind === "alert" ? bang : ""}${kind === "working" ? sweat : ""}
  `);
}

function vesper(kind: CharState): string {
  const mouth = kind === "happy"
    ? `<path d="M72 102 q8 6 16 0" fill="none" stroke="${INK}" stroke-width="2.4"/>`
    : kind === "alert"
      ? `<circle cx="80" cy="102" r="2.8" fill="${INK}"/>`
      : `<path d="M74 102 h12" stroke="${INK}" stroke-width="2.2"/>`;
  return svg(`
    <path d="M44 80 L80 16 L116 80 Z" fill="#3a2a4a" stroke="${INK}" stroke-width="3.1" stroke-linejoin="round"/>
    <path d="M56 80 h48" stroke="${INK}" stroke-width="3"/>
    <ellipse cx="80" cy="90" rx="24" ry="25" fill="${PAPER}" stroke="${INK}" stroke-width="3.3"/>
    <circle cx="70" cy="88" r="7.5" fill="none" stroke="${INK}" stroke-width="2.3"/>
    <circle cx="94" cy="88" r="7.5" fill="none" stroke="${INK}" stroke-width="2.3"/>
    <path d="M77.5 88 h9" stroke="${INK}" stroke-width="2.1"/>
    ${kind === "sleep" ? `<path d="M64 88 h12 M88 88 h12" stroke="${INK}" stroke-width="2.2"/>` : `<circle cx="70" cy="88" r="2.2" fill="${INK}"/><circle cx="94" cy="88" r="2.2" fill="${INK}"/>`}
    ${mouth}
    <path d="M48 114 q32 16 64 0 l8 40 H40z" fill="#4a3a58" stroke="${INK}" stroke-width="3.1"/>
    ${legs(kind, 154)}
    ${kind === "happy" ? spark : ""}${kind === "sleep" ? zzz : ""}${kind === "alert" ? bang : ""}${kind === "working" ? sweat : ""}
  `);
}

function sumi(kind: CharState): string {
  const eyes = kind === "sleep"
    ? `<path d="M64 80 h14 M86 80 h14" stroke="${INK}" stroke-width="3.1" stroke-linecap="round"/>`
    : `<circle cx="71" cy="80" r="2.5" fill="${INK}"/><circle cx="93" cy="80" r="2.5" fill="${INK}"/>`;
  const mouth = kind === "happy"
    ? `<path d="M72 96 q8 5 16 0" fill="none" stroke="${INK}" stroke-width="2.6"/>`
    : kind === "alert"
      ? `<circle cx="80" cy="96" r="2.8" fill="${INK}"/>`
      : `<path d="M73 96 h14" stroke="${INK}" stroke-width="2.6" stroke-linecap="round"/>`;
  return svg(`
    <path d="M54 70 q6-30 26-32 q24 2 28 32" fill="${INK}"/>
    <ellipse cx="80" cy="82" rx="26" ry="28" fill="${PAPER}" stroke="${INK}" stroke-width="4"/>
    ${eyes}${mouth}
    <path d="M44 112 h72 l6 42 H38z" fill="#efe6d6" stroke="${INK}" stroke-width="3.6"/>
    <path d="M80 112 v42" stroke="${INK}" stroke-width="2.4"/>
    ${legs(kind, 154)}
    ${kind === "happy" ? spark : ""}${kind === "sleep" ? zzz : ""}${kind === "alert" ? bang : ""}${kind === "working" ? sweat : ""}
  `);
}

export const BUILTIN_CAST: CharacterPack[] = [
  pack("ronin", "Ronin", ronin),
  pack("kaito", "Kaito", kaito),
  pack("sora", "Sora", sora),
  pack("nyx", "Nyx", nyx),
  pack("vesper", "Vesper", vesper),
  pack("sumi", "Sumi", sumi),
];

export const BUILTIN_CAST_IDS = BUILTIN_CAST.map((c) => c.id);

export function builtinCast(): CharacterPack[] {
  return BUILTIN_CAST;
}

export function findBuiltinCast(id: string | undefined | null): CharacterPack | undefined {
  if (!id) return undefined;
  return BUILTIN_CAST.find((c) => c.id === id);
}

export const DEFAULT_THUMB = svg(`
  <path d="M52 70 q6-28 28-30 q24 2 30 30" fill="${INK}"/>
  <ellipse cx="80" cy="84" rx="26" ry="28" fill="${PAPER}" stroke="${INK}" stroke-width="3.4"/>
  <circle cx="70" cy="82" r="3" fill="${INK}"/><circle cx="94" cy="82" r="3" fill="${INK}"/>
  <path d="M72 96 h16" stroke="${INK}" stroke-width="2.4"/>
`);
