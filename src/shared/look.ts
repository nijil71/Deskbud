// Built-in buddy look: hairstyle, glasses, outfit, extras and optional colour overrides.
// Defaults match the original Deskbud drawing so a fresh install looks unchanged.

import { isHexColor, resolveSkin, type Palette, type PaletteKey } from "./skins.ts";

export const HAIR_STYLES = ["default", "spiky", "long", "curly", "short", "bald"] as const;
export const GLASSES_STYLES = ["round", "square", "shades", "none"] as const;
export const OUTFITS = ["tee", "hoodie", "collar", "sweater"] as const;
export const EXTRAS = ["none", "cat", "antennae", "headphones", "halo"] as const;
export const LOOK_COLORS = ["hair", "skin", "shirt", "pants", "accent", "ink"] as const;

export type HairStyle = (typeof HAIR_STYLES)[number];
export type GlassesStyle = (typeof GLASSES_STYLES)[number];
export type Outfit = (typeof OUTFITS)[number];
export type Extra = (typeof EXTRAS)[number];
export type LookColor = (typeof LOOK_COLORS)[number];

export interface LookColors {
  hair?: string;
  skin?: string;
  shirt?: string;
  pants?: string;
  accent?: string;
  ink?: string;
}

export interface LookCfg {
  hair: HairStyle;
  glasses: GlassesStyle;
  outfit: Outfit;
  extra: Extra;
  colors: LookColors;
}

export const LOOK_DEFAULTS: LookCfg = {
  hair: "default",
  glasses: "round",
  outfit: "tee",
  extra: "none",
  colors: {},
};

export const HAIR_LABELS: Record<HairStyle, string> = {
  default: "Default", spiky: "Spiky", long: "Long", curly: "Curly", short: "Short", bald: "Bald",
};
export const GLASSES_LABELS: Record<GlassesStyle, string> = {
  round: "Round", square: "Square", shades: "Shades", none: "None",
};
export const OUTFIT_LABELS: Record<Outfit, string> = {
  tee: "Tee", hoodie: "Hoodie", collar: "Collar", sweater: "Sweater",
};
export const EXTRA_LABELS: Record<Extra, string> = {
  none: "None", cat: "Cat ears", antennae: "Antennae", headphones: "Headphones", halo: "Halo",
};
export const COLOR_LABELS: Record<LookColor, string> = {
  hair: "Hair", skin: "Skin", shirt: "Shirt", pants: "Pants", accent: "Accent", ink: "Ink",
};

function oneOf<T extends string>(v: unknown, allowed: readonly T[], fallback: T): T {
  return typeof v === "string" && (allowed as readonly string[]).includes(v) ? (v as T) : fallback;
}

function readColors(raw: unknown): LookColors {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
  const o = raw as Record<string, unknown>;
  const out: LookColors = {};
  for (const k of LOOK_COLORS) {
    const v = o[k];
    if (isHexColor(v)) out[k] = v.trim().toLowerCase();
  }
  return out;
}

/** Repair a saved look. Unknown parts and bad colours fall back to the defaults. */
export function normalizeLook(raw: unknown): LookCfg {
  const o = raw && typeof raw === "object" && !Array.isArray(raw) ? (raw as Record<string, unknown>) : {};
  return {
    hair: oneOf(o.hair, HAIR_STYLES, LOOK_DEFAULTS.hair),
    glasses: oneOf(o.glasses, GLASSES_STYLES, LOOK_DEFAULTS.glasses),
    outfit: oneOf(o.outfit, OUTFITS, LOOK_DEFAULTS.outfit),
    extra: oneOf(o.extra, EXTRAS, LOOK_DEFAULTS.extra),
    colors: readColors(o.colors),
  };
}

export function lookIsDefault(look: LookCfg): boolean {
  return look.hair === "default" && look.glasses === "round" && look.outfit === "tee"
    && look.extra === "none" && LOOK_COLORS.every((k) => !look.colors[k]);
}

/** Skin palette with the live colour overrides on top. */
export function paletteWithLook(skinId: string, look: LookCfg): Palette {
  const pal = { ...resolveSkin(skinId).palette };
  for (const k of LOOK_COLORS) {
    const c = look.colors[k];
    if (c) pal[k] = c;
  }
  return pal;
}

export function lookPaletteVars(skinId: string, look: LookCfg): Record<string, string> {
  const pal = paletteWithLook(skinId, look);
  const out: Record<string, string> = {};
  for (const k of Object.keys(pal) as PaletteKey[]) out[`--${k}`] = pal[k];
  return out;
}

/** Put skin colours, then customizer overrides, on an element. */
export function applyLookVars(el: { style: CSSStyleDeclaration }, skinId: string, look: LookCfg) {
  const vars = lookPaletteVars(skinId, look);
  for (const k of Object.keys(vars)) el.style.setProperty(k, vars[k]);
}

export function resetLookColors(look: LookCfg): LookCfg {
  return { ...look, colors: {} };
}

/** A skin pack payload for Save as skin. */
export function lookAsSkin(id: string, name: string, skinId: string, look: LookCfg) {
  return {
    id,
    name,
    author: "You",
    version: "1.0.0",
    palette: paletteWithLook(skinId, look),
    layers: {},
  };
}
