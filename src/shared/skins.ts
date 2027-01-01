// Skin packs: built-in palettes plus user skins from the data folder's skins/.
// Colours land on the same CSS variables the rig already uses (--ink, --paper, --skin…),
// so animations, expressions and props keep working. Custom SVG layers are sanitised
// before they ever touch the page.

export const DEFAULT_SKIN = "ink";

export const PALETTE_KEYS = ["ink", "paper", "hair", "skin", "shirt", "pants", "accent", "glass", "blush"] as const;
export type PaletteKey = (typeof PALETTE_KEYS)[number];
export type Palette = Record<PaletteKey, string>;

export interface SkinLayers {
  overlay?: string;
  hat?: string;
  accessory?: string;
}

export interface SkinPack {
  id: string;
  name: string;
  author: string;
  version: string;
  builtin: boolean;
  palette: Palette;
  layers: SkinLayers;
}

export const MAX_SVG = 24_000;
export const MAX_JSON = 64_000;
const ID_RE = /^[a-z0-9][a-z0-9_-]{0,47}$/;
const HEX_RE = /^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;

const INK: Palette = {
  ink: "#161313", paper: "#ffffff", hair: "#161313", skin: "#ffffff", shirt: "#ffffff",
  pants: "#161313", accent: "#5aa9e6", glass: "#161313", blush: "#ff9aa2",
};

/** Built-in looks. `ink` is Default; Night and Color stay as they were; Neon and Paper are starters. */
export const BUILTIN: SkinPack[] = [
  pack("ink", "Default", INK),
  pack("night", "Night", {
    ink: "#f3efe6", paper: "#24232a", hair: "#f3efe6", skin: "#24232a", shirt: "#24232a",
    pants: "#f3efe6", accent: "#7cc4f5", glass: "#f3efe6", blush: "#ff7a90",
  }),
  pack("color", "Colour", {
    ink: "#1d1a1a", paper: "#ffffff", hair: "#2e211b", skin: "#f8dcc0", shirt: "#6fa8dc",
    pants: "#2f3a4d", accent: "#f29e4c", glass: "#1f3b73", blush: "#f59a9a",
  }),
  pack("neon", "Neon", {
    ink: "#d7fbff", paper: "#141622", hair: "#5ce1ff", skin: "#1b1e2c", shirt: "#171a28",
    pants: "#5ce1ff", accent: "#ff4fd8", glass: "#9af6ff", blush: "#ff6b9d",
  }),
  pack("paper", "Paper", {
    ink: "#3a2a1c", paper: "#f3e6c8", hair: "#4a3220", skin: "#f3e6c8", shirt: "#efe0bc",
    pants: "#5a4030", accent: "#c45c26", glass: "#3a2a1c", blush: "#d4897a",
  }),
];

const BUILTIN_IDS = new Set(BUILTIN.map((s) => s.id));

function pack(id: string, name: string, palette: Palette): SkinPack {
  return { id, name, author: "Deskbud", version: "1.0.0", builtin: true, palette, layers: {} };
}

/** CSS custom properties for a palette, as the rig and comic already expect. */
export function paletteVars(p: Palette): Record<string, string> {
  const out: Record<string, string> = {};
  for (const k of PALETTE_KEYS) out[`--${k}`] = p[k];
  return out;
}

/** Kept so older call sites can still read the three original skins by id. */
export const SKINS: Record<string, Record<string, string>> = Object.fromEntries(
  BUILTIN.map((s) => [s.id, paletteVars(s.palette)]),
);

let custom: SkinPack[] = [];

export function customSkins(): SkinPack[] { return custom; }
export function allSkins(): SkinPack[] { return [...BUILTIN, ...custom]; }

export function setCustomSkins(list: SkinPack[]) {
  custom = list.filter((s) => s && !s.builtin && ID_RE.test(s.id) && !BUILTIN_IDS.has(s.id));
}

export function findSkin(id: string | undefined | null): SkinPack | undefined {
  if (!id) return undefined;
  return allSkins().find((s) => s.id === id);
}

/** The skin to draw: the chosen one, or Default if it is missing or invalid. */
export function resolveSkin(id: string | undefined | null): SkinPack {
  return findSkin(id) ?? BUILTIN[0];
}

export function resolveSkinId(id: string | undefined | null): string {
  return resolveSkin(id).id;
}

export function isHexColor(v: unknown): v is string {
  return typeof v === "string" && HEX_RE.test(v.trim());
}

export function isSkinId(v: unknown): v is string {
  return typeof v === "string" && ID_RE.test(v);
}

function asObj(v: unknown): Record<string, unknown> | null {
  return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : null;
}

function str(v: unknown, max: number): string {
  return typeof v === "string" ? v.trim().slice(0, max) : "";
}

function colorOf(v: unknown): string | undefined {
  if (!isHexColor(v)) return undefined;
  return (v as string).trim().toLowerCase();
}

function pickColor(src: Record<string, unknown> | null, keys: string[]): string | undefined {
  if (!src) return undefined;
  for (const k of keys) {
    const c = colorOf(src[k]) ?? colorOf(src[`--${k}`]);
    if (c) return c;
  }
  return undefined;
}

/** Read palette / fill / stroke / eye / glasses / accessory colour overrides. Unknown keys ignored. */
export function readPalette(raw: unknown): Palette {
  const o = asObj(raw) ?? {};
  const pal = asObj(o.palette) ?? asObj(o.colors) ?? o;
  const fill = asObj(o.fill);
  const stroke = asObj(o.stroke);
  const eye = asObj(o.eye) ?? asObj(o.eyes);
  const glasses = asObj(o.glasses);
  const accessory = asObj(o.accessory);
  const base = { ...INK };
  const set = (k: PaletteKey, c: string | undefined) => { if (c) base[k] = c; };
  for (const k of PALETTE_KEYS) set(k, pickColor(pal, [k]));
  set("skin", pickColor(fill, ["skin", "face"]));
  set("shirt", pickColor(fill, ["shirt"]));
  set("hair", pickColor(fill, ["hair"]));
  set("paper", pickColor(fill, ["paper"]));
  set("pants", pickColor(fill, ["pants"]));
  set("ink", pickColor(stroke, ["color", "ink", "stroke"]));
  set("paper", pickColor(eye, ["fill", "white", "paper"]));
  set("glass", pickColor(glasses, ["stroke", "color", "glass"]));
  set("accent", pickColor(accessory, ["color", "fill", "accent"]));
  return base;
}

function layerMarkup(v: unknown): string {
  if (typeof v === "string") return v;
  const o = asObj(v);
  if (!o) return "";
  if (typeof o.svg === "string") return o.svg;
  if (typeof o.markup === "string") return o.markup;
  return "";
}

export function readLayers(raw: unknown): SkinLayers {
  const o = asObj(raw);
  if (!o) return {};
  const layers = asObj(o.layers) ?? o;
  const overlay = sanitizeSvg(layerMarkup(layers.overlay) || layerMarkup(o.overlay));
  const hat = sanitizeSvg(layerMarkup(layers.hat) || layerMarkup(o.hat));
  const accessory = sanitizeSvg(layerMarkup(layers.accessory) || layerMarkup(o.accessorySvg) || (typeof o.accessory === "string" ? o.accessory : ""));
  const out: SkinLayers = {};
  if (overlay) out.overlay = overlay;
  if (hat) out.hat = hat;
  if (accessory) out.accessory = accessory;
  return out;
}

/** Parse a skin.json object (or a .json pack). Returns null if the id is unusable. */
export function parseSkin(raw: unknown, fallbackId = ""): SkinPack | null {
  const o = asObj(raw);
  if (!o) return null;
  const id = (str(o.id, 48) || fallbackId).toLowerCase();
  if (!isSkinId(id) || BUILTIN_IDS.has(id)) return null;
  const name = str(o.name, 40) || id;
  return {
    id,
    name,
    author: str(o.author, 40),
    version: str(o.version, 20) || "1.0.0",
    builtin: false,
    palette: readPalette(o),
    layers: readLayers(o),
  };
}

export function parseSkinJson(text: string, fallbackId = ""): SkinPack | null {
  if (typeof text !== "string" || text.length > MAX_JSON) return null;
  try { return parseSkin(JSON.parse(text), fallbackId); }
  catch { return null; }
}

// ------------------------------------------------------------------ SVG sanitiser (no DOM: unit tests run in Node)

const ALLOWED_TAGS = new Set([
  "svg", "g", "path", "circle", "ellipse", "rect", "line", "polyline", "polygon",
  "text", "tspan", "defs", "clippath", "lineargradient", "radialgradient", "stop",
  "title", "desc", "use", "symbol", "marker",
]);
const DROP_WITH_CONTENT = new Set([
  "script", "foreignobject", "iframe", "object", "embed", "link", "meta", "style",
  "animate", "animatetransform", "animatemotion", "set", "handler", "listener",
  "audio", "video", "canvas", "math", "image",
]);
const ALLOWED_ATTR = new Set([
  "d", "fill", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-dasharray",
  "stroke-dashoffset", "stroke-opacity", "fill-opacity", "opacity", "transform", "cx", "cy", "r",
  "rx", "ry", "x", "y", "x1", "y1", "x2", "y2", "width", "height", "points", "viewbox",
  "preserveaspectratio", "class", "id", "clip-path", "clip-rule", "fill-rule", "offset",
  "stop-color", "stop-opacity", "gradientunits", "gradienttransform", "fx", "fy",
  "font-size", "font-weight", "font-family", "text-anchor", "dominant-baseline",
  "dx", "dy", "rotate", "marker-end", "marker-start", "marker-mid", "orient",
  "markerwidth", "markerheight", "refx", "refy", "xmlns", "role", "aria-hidden",
]);

// SVG loaded through <img> is XML: unlike inline HTML, names are case sensitive.
const SVG_CANONICAL_NAMES: Readonly<Record<string, string>> = { viewbox: "viewBox", preserveaspectratio: "preserveAspectRatio", gradientunits: "gradientUnits", gradienttransform: "gradientTransform", markerwidth: "markerWidth", markerheight: "markerHeight", refx: "refX", refy: "refY", clippath: "clipPath", lineargradient: "linearGradient", radialgradient: "radialGradient" };
function canonicalSvgName(name: string): string { return SVG_CANONICAL_NAMES[name] ?? name; }

function decodeEntities(s: string): string {
  return s.replace(/&(#x[0-9a-fA-F]+|#\d+|[a-zA-Z]+);/g, (all, e: string) => {
    if (e[0] === "#") {
      const n = e[1] === "x" || e[1] === "X" ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
      return Number.isFinite(n) ? String.fromCharCode(n) : "";
    }
    const named: Record<string, string> = { lt: "<", gt: ">", amp: "&", quot: '"', apos: "'", colon: ":" };
    return named[e.toLowerCase()] ?? "";
  });
}

function dangerousUrl(v: string): boolean {
  const t = decodeEntities(v).trim().toLowerCase().replace(/[\s\0]/g, "");
  if (!t) return false;
  if (t.startsWith("#") && /^#[\w:.-]+$/.test(t)) return false;
  if (t.startsWith("javascript:") || t.startsWith("vbscript:") || t.startsWith("data:") || t.startsWith("http:") || t.startsWith("https:") || t.startsWith("//") || t.includes("://")) return true;
  return !t.startsWith("#");
}

function safePaint(v: string): boolean {
  const t = decodeEntities(v).trim().toLowerCase();
  if (!t || t === "none" || t === "currentcolor" || t === "transparent") return true;
  if (HEX_RE.test(t) || /^[a-z]+$/.test(t)) return true;
  if (/^rgba?\(\s*[\d.]+%?\s*,\s*[\d.]+%?\s*,\s*[\d.]+%?(?:\s*,\s*[\d.]+)?\s*\)$/.test(t)) return true;
  if (/^var\(--[a-z0-9-]+\)$/.test(t)) return true;
  if (t.startsWith("url(")) {
    const inner = t.slice(4, t.endsWith(")") ? -1 : undefined).replace(/['"]/g, "").trim();
    return inner.startsWith("#") && !dangerousUrl(inner);
  }
  return false;
}

function safeAttr(name: string, value: string): string | null {
  const n = name.toLowerCase();
  if (n.startsWith("on") || n.includes(":") && n !== "xlink:href") return null;
  if (n === "href" || n === "xlink:href" || n === "src") {
    const t = decodeEntities(value).trim();
    return t.startsWith("#") && !dangerousUrl(t) ? t : null;
  }
  if (n === "style") {
    const t = decodeEntities(value).toLowerCase();
    if (/url\s*\(|expression|javascript|@import|behavior|-moz-binding/.test(t)) return null;
    return value;
  }
  if (!ALLOWED_ATTR.has(n) && n !== "xlink:href") return null;
  if (n === "fill" || n === "stroke" || n === "stop-color") return safePaint(value) ? value : null;
  if (/javascript:|vbscript:|data:/i.test(decodeEntities(value))) return null;
  return value;
}

/** Strip scripts, handlers, foreignObject, external images/uses, and javascript: URIs. */
export function sanitizeSvg(input: unknown): string {
  if (typeof input !== "string") return "";
  let s = input.trim();
  if (!s || s.length > MAX_SVG) return "";
  s = s.replace(/<!--[\s\S]*?-->/g, "").replace(/<!\[CDATA\[[\s\S]*?\]\]>/g, "").replace(/<\?[\s\S]*?\?>/g, "");
  const out: string[] = [];
  const stack: { tag: string; drop: boolean }[] = [];
  let i = 0;
  const dropping = () => stack.some((x) => x.drop);

  while (i < s.length) {
    const lt = s.indexOf("<", i);
    if (lt < 0) {
      if (!dropping()) out.push(escapeText(s.slice(i)));
      break;
    }
    if (lt > i && !dropping()) out.push(escapeText(s.slice(i, lt)));
    const gt = s.indexOf(">", lt + 1);
    if (gt < 0) break;
    const raw = s.slice(lt + 1, gt).trim();
    i = gt + 1;
    if (!raw || raw.startsWith("!")) continue;

    const closing = raw.startsWith("/");
    const body = closing ? raw.slice(1).trim() : raw;
    const self = !closing && /\/\s*$/.test(body);
    const inner = self ? body.replace(/\/\s*$/, "").trim() : body;
    const m = inner.match(/^([A-Za-z][\w:.-]*)/);
    if (!m) continue;
    const tag = m[1].toLowerCase().replace(/^svg:/, "");

    if (closing) {
      const top = stack.pop();
      if (top && !top.drop && !dropping()) out.push(`</${canonicalSvgName(top.tag)}>`);
      continue;
    }

    const drop = DROP_WITH_CONTENT.has(tag) || !ALLOWED_TAGS.has(tag);
    if (drop) {
      if (!self) stack.push({ tag, drop: true });
      continue;
    }
    if (dropping()) {
      if (!self) stack.push({ tag, drop: true });
      continue;
    }

    const attrs: string[] = [];
    const attrRe = /([^\s=]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?/g;
    const rest = inner.slice(m[1].length);
    let am: RegExpExecArray | null;
    while ((am = attrRe.exec(rest))) {
      const name = am[1];
      const value = am[2] ?? am[3] ?? am[4] ?? "";
      const safe = safeAttr(name, value);
      if (safe == null) continue;
      attrs.push(`${canonicalSvgName(name.toLowerCase())}="${safe.replace(/&/g, "&amp;").replace(/"/g, "&quot;")}"`);
    }
    // <use> / leftover href must be a fragment; drop the node if it pointed elsewhere
    if (tag === "use" && !attrs.some((a) => a.startsWith("href=") || a.startsWith("xlink:href="))) continue;

    const open = `<${canonicalSvgName(tag)}${attrs.length ? " " + attrs.join(" ") : ""}${self ? " /" : ""}>`;
    out.push(open);
    if (!self) stack.push({ tag, drop: false });
  }
  while (stack.length) {
    const top = stack.pop()!;
    if (!top.drop) out.push(`</${canonicalSvgName(top.tag)}>`);
  }
  const cleaned = out.join("").trim();
  return cleaned.length > MAX_SVG ? "" : cleaned;
}

function escapeText(t: string): string {
  return t.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

/** Documented example dropped into the user's skins folder. */
export const STARTER_TEMPLATE: SkinPack = {
  id: "my-first-skin",
  name: "My first skin",
  author: "You",
  version: "1.0.0",
  builtin: false,
  palette: {
    ink: "#2b2118", paper: "#fff6e4", hair: "#3d2b1f", skin: "#fff6e4", shirt: "#f3e2c0",
    pants: "#3d2b1f", accent: "#d06a2b", glass: "#2b2118", blush: "#e39a8c",
  },
  layers: {
    overlay: `<g class="skin-mark"><circle cx="38" cy="30" r="5.5" fill="var(--accent)" stroke="var(--ink)" stroke-width="2"/></g>`,
  },
};

/** Load sanitised packs from the data folder. Missing Tauri (tests, gallery) leaves only built-ins. */
export async function refreshCustomSkins(): Promise<SkinPack[]> {
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    const list = await invoke<unknown[]>("skins_list");
    const packs: SkinPack[] = [];
    for (const item of list ?? []) {
      const parsed = parseSkin(item, typeof (item as { id?: string })?.id === "string" ? (item as { id: string }).id : "");
      if (parsed) packs.push(parsed);
    }
    setCustomSkins(packs);
  } catch {
    setCustomSkins([]);
  }
  return customSkins();
}

export function starterTemplateJson(): string {
  const t = STARTER_TEMPLATE;
  return JSON.stringify({
    id: t.id,
    name: t.name,
    author: t.author,
    version: t.version,
    palette: t.palette,
    layers: t.layers,
  }, null, 2) + "\n";
}
