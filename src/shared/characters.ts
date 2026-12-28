// Bring-your-own character packs: a folder with character.json (or pack.json) and state images.
// Missing states fall back to idle. Paths stay inside the pack; SVG is sanitised.

import { isSkinId, sanitizeSvg } from "./skins.ts";
import { BUILTIN_CAST_IDS, builtinCast, findBuiltinCast } from "./builtin-chars.ts";

export const BUILTIN_CHARACTER = "builtin";
export const CHAR_STATES = ["idle", "walk", "working", "happy", "sleep", "alert"] as const;
export type CharState = (typeof CHAR_STATES)[number];

export const MAX_CHAR_JSON = 32_000;
export const MAX_CHAR_SVG = 48_000;
export const MAX_CHAR_IMAGE = 512_000;
export const MAX_CHAR_PACK = 2_000_000;

const FILE_RE = /^[a-z0-9][a-z0-9._-]{0,62}\.(png|webp|svg|gif)$/i;

export interface CharAsset {
  kind: "svg" | "img";
  mime: string;
  /** Sanitised SVG markup, or a data: URL for raster / GIF. */
  src: string;
}

export interface CharacterPack {
  id: string;
  name: string;
  author: string;
  version: string;
  scale: number;
  flipOnLeft: boolean;
  pixelated: boolean;
  states: Partial<Record<CharState, CharAsset>>;
}

export function isReservedCharId(v: unknown): boolean {
  return typeof v === "string" && (v === BUILTIN_CHARACTER || BUILTIN_CAST_IDS.includes(v));
}

export function isCharId(v: unknown): v is string {
  return typeof v === "string" && isSkinId(v) && !isReservedCharId(v);
}

export function isCharFile(name: unknown): name is string {
  return typeof name === "string" && FILE_RE.test(name) && !name.includes("..");
}

export function isCharState(v: unknown): v is CharState {
  return typeof v === "string" && (CHAR_STATES as readonly string[]).includes(v);
}

function asObj(v: unknown): Record<string, unknown> | null {
  return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : null;
}

function str(v: unknown, max: number): string {
  return typeof v === "string" ? v.trim().slice(0, max) : "";
}

function clampScale(v: unknown): number {
  const n = typeof v === "number" ? v : typeof v === "string" ? Number(v) : 1;
  if (!Number.isFinite(n)) return 1;
  return Math.min(2.2, Math.max(0.4, n));
}

function mimeOf(name: string): string {
  const n = name.toLowerCase();
  if (n.endsWith(".png")) return "image/png";
  if (n.endsWith(".webp")) return "image/webp";
  if (n.endsWith(".gif")) return "image/gif";
  return "image/svg+xml";
}

/** Reject traversal, absolute paths, URLs and anything that is not a pack-local file name. */
export function safeCharPath(name: unknown): string | null {
  if (typeof name !== "string") return null;
  const t = name.trim();
  if (!t || t.length > 64) return null;
  if (t.includes("..") || t.includes("/") || t.includes("\\") || t.includes(":") || t.includes("%")) return null;
  if (/^[a-z]+:/i.test(t) || t.startsWith("//")) return null;
  return isCharFile(t) ? t : null;
}

function readAsset(raw: unknown): CharAsset | null {
  const o = asObj(raw);
  if (!o) return null;
  if (o.kind === "svg" && typeof o.src === "string") {
    const clean = sanitizeSvg(o.src);
    if (!clean) return null;
    return { kind: "svg", mime: "image/svg+xml", src: clean };
  }
  if (o.kind === "img" && typeof o.src === "string" && typeof o.mime === "string") {
    if (!/^data:image\/(png|webp|gif|svg\+xml);base64,[a-z0-9+/=\s]+$/i.test(o.src)) return null;
    if (o.src.length > MAX_CHAR_IMAGE * 2) return null;
    return { kind: "img", mime: o.mime, src: o.src };
  }
  return null;
}

/** Parse a pack already loaded by Rust (states hold sanitised assets). */
export function parseCharacter(raw: unknown, fallbackId = ""): CharacterPack | null {
  const o = asObj(raw);
  if (!o) return null;
  const id = (str(o.id, 48) || fallbackId).toLowerCase();
  if (!isCharId(id)) return null;
  const statesIn = asObj(o.states) ?? {};
  const states: CharacterPack["states"] = {};
  for (const key of CHAR_STATES) {
    const asset = readAsset(statesIn[key]);
    if (asset) states[key] = asset;
  }
  if (!states.idle) return null;
  return {
    id,
    name: str(o.name, 40) || id,
    author: str(o.author, 40),
    version: str(o.version, 20) || "1.0.0",
    scale: clampScale(o.scale),
    flipOnLeft: o.flipOnLeft !== false,
    pixelated: o.pixelated === true,
    states,
  };
}

export function parseCharacterJson(text: string, fallbackId = ""): CharacterPack | null {
  if (typeof text !== "string" || text.length > MAX_CHAR_JSON) return null;
  try { return parseCharacter(JSON.parse(text), fallbackId); }
  catch { return null; }
}

/** Manifest-only parse used by tests: states are file names, idle is required. */
export function parseManifest(raw: unknown, fallbackId = ""): {
  id: string; name: string; author: string; version: string;
  scale: number; flipOnLeft: boolean; pixelated: boolean;
  files: Partial<Record<CharState, string>>;
} | null {
  const o = asObj(raw);
  if (!o) return null;
  const id = (str(o.id, 48) || fallbackId).toLowerCase();
  if (!isCharId(id)) return null;
  const states = asObj(o.states) ?? {};
  const files: Partial<Record<CharState, string>> = {};
  for (const key of CHAR_STATES) {
    const file = safeCharPath(states[key] ?? (key === "idle" ? o.idle : undefined));
    if (file) files[key] = file;
  }
  if (!files.idle) return null;
  return {
    id,
    name: str(o.name, 40) || id,
    author: str(o.author, 40),
    version: str(o.version, 20) || "1.0.0",
    scale: clampScale(o.scale),
    flipOnLeft: o.flipOnLeft !== false,
    pixelated: o.pixelated === true,
    files,
  };
}

export function stateAsset(pack: CharacterPack, state: string): CharAsset {
  const key = isCharState(state) ? state : "idle";
  return pack.states[key] ?? pack.states.idle!;
}

export function assetUrl(asset: CharAsset): string {
  if (asset.kind === "img") return asset.src;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(asset.src)}`;
}

/** Map a buddy action / pose onto a pack state. Unknown actions use idle. */
export function stateForAction(action: string, opts: { sleeping?: boolean; walking?: boolean; happy?: boolean; alert?: boolean } = {}): CharState {
  const a = action.toLowerCase();
  if (opts.sleeping || /sleep|nap|doze/.test(a)) return "sleep";
  if (opts.alert || /alert|ask|page|meet|notify|claudeask|sign/.test(a)) return "alert";
  if (opts.happy || /happy|pet|cheer|celebrat|dance|wave|hop|party/.test(a)) return "happy";
  if (/work|type|laptop|claude|build|read|hammer|flask/.test(a)) return "working";
  if (opts.walking || /walk|roam|climb|visit|stroll/.test(a)) return "walk";
  return "idle";
}

let custom: CharacterPack[] = [];

export function customCharacters(): CharacterPack[] { return custom; }
/** `thumb`: none for the default one, whose picture is drawn from the live rig (daycard.ts defaultFigure). */
export function allCharacters(): { id: string; name: string; thumb?: string }[] {
  return [
    { id: BUILTIN_CHARACTER, name: "Default" },
    ...builtinCast().map((c) => ({ id: c.id, name: c.name, thumb: c.states.idle?.src })),
    ...custom.map((c) => ({ id: c.id, name: c.name, thumb: c.states.idle?.src })),
  ];
}

export function setCustomCharacters(list: CharacterPack[]) {
  custom = list.filter((c) => c && isCharId(c.id) && c.states.idle);
}

export function findCharacter(id: string | undefined | null): CharacterPack | undefined {
  if (!id || id === BUILTIN_CHARACTER) return undefined;
  return findBuiltinCast(id) ?? custom.find((c) => c.id === id);
}

export function resolveCharacterId(id: string | undefined | null): string {
  if (!id || id === BUILTIN_CHARACTER) return BUILTIN_CHARACTER;
  return findCharacter(id)?.id ?? BUILTIN_CHARACTER;
}

export async function refreshCustomCharacters(): Promise<CharacterPack[]> {
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    const list = await invoke<unknown[]>("characters_list");
    const packs: CharacterPack[] = [];
    for (const item of list ?? []) {
      const parsed = parseCharacter(item, typeof (item as { id?: string })?.id === "string" ? (item as { id: string }).id : "");
      if (parsed) packs.push(parsed);
    }
    setCustomCharacters(packs);
  } catch {
    setCustomCharacters([]);
  }
  return customCharacters();
}

export const STARTER_ID = "pip";

export function starterManifest() {
  return {
    id: STARTER_ID,
    name: "Pip",
    author: "You",
    version: "1.0.0",
    scale: 1,
    flipOnLeft: true,
    pixelated: false,
    states: {
      idle: "idle.svg",
      walk: "walk.svg",
      working: "working.svg",
      happy: "happy.svg",
      sleep: "sleep.svg",
      alert: "alert.svg",
    },
  };
}

