// Capture Studio helpers: smart names, the recent-captures ring, secret/PII spans, and
// redaction geometry. Pure functions so npm test can cover them without a window.

export const CAPTURE_LIMIT = 24;

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface OcrWord {
  text: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface SecretHit {
  kind: "key" | "email" | "phone" | "ip" | "url" | "env" | "jwt" | "bearer";
  text: string;
  start: number;
  end: number;
}

export interface CaptureMeta {
  id: string;
  name: string;
  w: number;
  h: number;
  at: number;
  app: string;
}

export type Pad = "none" | "s" | "m" | "l";
export type Radius = 0 | 10 | 16 | 24;
export type Shadow = "none" | "soft" | "deep";
export type Aspect = "auto" | "16:9" | "4:3" | "1:1";
export type BackdropId = "paper" | "studio" | "slate" | "sunset" | "fog" | "mesh" | "clear";

export const PAD_PX: Record<Pad, number> = { none: 0, s: 28, m: 52, l: 84 };

export const BACKDROPS: { id: BackdropId; label: string }[] = [
  { id: "paper", label: "Warm Paper" },
  { id: "studio", label: "Soft Studio Dark" },
  { id: "slate", label: "Ink Slate" },
  { id: "sunset", label: "Subtle Warm Sunset" },
  { id: "fog", label: "Soft Fog" },
  { id: "mesh", label: "Clean Mesh" },
  { id: "clear", label: "Transparent" },
];

/** App or window title → a short filename slug. Empty / junk falls back to "screen". */
export function slugApp(raw: string): string {
  const last = (raw.replace(/\\/g, "/").split("/").filter(Boolean).pop() ?? raw).trim();
  const base = last.replace(/\.exe$/i, "").trim();
  const slug = base
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 24)
    .replace(/-+$/g, "");
  return slug || "screen";
}

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

/** `deskbud-2026-12-27-vscode-1102.png`, with `-2` if that name is already taken. */
export function smartName(opts: { at?: Date; app?: string; taken?: Iterable<string> } = {}): string {
  const d = opts.at ?? new Date();
  const stamp = `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
  const hm = `${pad2(d.getHours())}${pad2(d.getMinutes())}`;
  const stem = `deskbud-${stamp}-${slugApp(opts.app ?? "")}-${hm}`;
  const taken = new Set([...(opts.taken ?? [])].map((s) => s.toLowerCase()));
  let name = `${stem}.png`;
  let n = 2;
  while (taken.has(name.toLowerCase())) {
    name = `${stem}-${n}.png`;
    n += 1;
  }
  return name;
}

/** Keep a filename Windows will accept; empty input becomes `deskbud-capture.png`. */
export function sanitizeFileName(name: string): string {
  const trimmed = name.trim().replace(/[/\\?%*:|"<>]/g, "-").replace(/\s+/g, "-");
  const cleaned = trimmed.replace(/[^a-zA-Z0-9._-]+/g, "-").replace(/-+/g, "-").replace(/^[.-]+|[.-]+$/g, "");
  const stem = (cleaned.toLowerCase().endsWith(".png") ? cleaned.slice(0, -4) : cleaned).replace(/[.-]+$/g, "");
  return `${(stem || "deskbud-capture").slice(0, 76)}.png`;
}

/** Newest first, bounded. Returns the kept list and the entries that fell off. */
export function ringPush<T extends { id: string }>(items: T[], item: T, limit = CAPTURE_LIMIT): { items: T[]; dropped: T[] } {
  const next = [item, ...items.filter((x) => x.id !== item.id)];
  if (next.length <= limit) return { items: next, dropped: [] };
  return { items: next.slice(0, limit), dropped: next.slice(limit) };
}

export function ringRemove<T extends { id: string }>(items: T[], id: string): T[] {
  return items.filter((x) => x.id !== id);
}

const PREFIXES = [
  "sk-", "sk_live_", "sk_test_", "rk_live_", "pk_live_",
  "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_",
  "glpat-", "xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-",
  "AKIA", "ASIA", "AIza", "hf_", "npm_", "pypi-",
];

const EMAIL = /[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}/gi;
const IPV4 = /\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b/g;
const PHONE = /(?:\+?\d{1,3}[\s.-]?)?(?:\(?\d{3}\)?[\s.-]?)\d{3}[\s.-]?\d{4}\b/g;
const JWT = /\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b/g;
const BEARER = /\bBearer\s+[A-Za-z0-9._\-+/=]{12,}/gi;
const URL_CRED = /\b[a-z][a-z0-9+.-]*:\/\/[^\s/:@]+:[^\s/@]+@[^\s]+/gi;
const ENV_LINE = /\b(?:API[_-]?KEY|TOKEN|SECRET|PASSWORD|PASSWD|ACCESS[_-]?KEY|PRIVATE[_-]?KEY|AUTH)\s*[=:]\s*['"]?([^\s'"]{6,})/gi;
const PREFIXED = new RegExp(`\\b(?:${PREFIXES.map((p) => p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})[A-Za-z0-9_\\-]{8,}`, "g");

function pushHit(out: SecretHit[], hit: SecretHit) {
  if (hit.end <= hit.start) return;
  if (out.some((h) => !(hit.end <= h.start || hit.start >= h.end) && h.kind === hit.kind)) return;
  out.push(hit);
}

/** Sensitive spans in a line of OCR (or any) text. Ordinary code identifiers are left alone. */
export function findSecrets(text: string): SecretHit[] {
  const out: SecretHit[] = [];
  const scan = (re: RegExp, kind: SecretHit["kind"], group = 0) => {
    re.lastIndex = 0;
    let m: RegExpExecArray | null;
    while ((m = re.exec(text))) {
      const raw = group ? m[group] : m[0];
      if (!raw) continue;
      const start = group ? m.index + m[0].indexOf(raw) : m.index;
      pushHit(out, { kind, text: raw, start, end: start + raw.length });
    }
  };
  scan(JWT, "jwt");
  scan(BEARER, "bearer");
  scan(PREFIXED, "key");
  scan(ENV_LINE, "env", 1);
  scan(EMAIL, "email");
  scan(URL_CRED, "url");
  scan(IPV4, "ip");
  scan(PHONE, "phone");
  return out
    .filter((h) => h.kind !== "phone" || !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(text.trim()))
    .filter((h) => h.kind !== "phone" || (h.text.replace(/\D/g, "").length >= 10 && h.text.replace(/\D/g, "").length <= 15))
    .sort((a, b) => a.start - b.start);
}

export function unionBox(a: Box, b: Box): Box {
  const x = Math.min(a.x, b.x);
  const y = Math.min(a.y, b.y);
  return { x, y, w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y };
}

export function inflateBox(b: Box, pad: number, maxW = 1, maxH = 1): Box {
  const x = Math.max(0, b.x - pad);
  const y = Math.max(0, b.y - pad);
  return {
    x,
    y,
    w: Math.min(maxW, b.x + b.w + pad) - x,
    h: Math.min(maxH, b.y + b.h + pad) - y,
  };
}

export function clampBox(b: Box, maxW = 1, maxH = 1): Box {
  const x = Math.min(Math.max(0, b.x), maxW);
  const y = Math.min(Math.max(0, b.y), maxH);
  return { x, y, w: Math.min(maxW - x, Math.max(0, b.w)), h: Math.min(maxH - y, Math.max(0, b.h)) };
}

export function normBox(b: Box, imgW: number, imgH: number): Box {
  const w = Math.max(1, imgW);
  const h = Math.max(1, imgH);
  return { x: b.x / w, y: b.y / h, w: b.w / w, h: b.h / h };
}

export function denormBox(b: Box, imgW: number, imgH: number): Box {
  return { x: b.x * imgW, y: b.y * imgH, w: b.w * imgW, h: b.h * imgH };
}

/** Map a drag on the preview (CSS pixels) onto a 0–1 box on the source image. */
export function dragToNorm(
  x0: number, y0: number, x1: number, y1: number,
  view: { x: number; y: number; w: number; h: number },
): Box | null {
  if (view.w <= 0 || view.h <= 0) return null;
  const ax = (Math.min(x0, x1) - view.x) / view.w;
  const ay = (Math.min(y0, y1) - view.y) / view.h;
  const bx = (Math.max(x0, x1) - view.x) / view.w;
  const by = (Math.max(y0, y1) - view.y) / view.h;
  const box = clampBox({ x: ax, y: ay, w: bx - ax, h: by - ay });
  return box.w < 0.008 || box.h < 0.008 ? null : box;
}

/** Words whose text overlaps a secret span on this line, unioned into one box. */
export function boxesForLine(line: string, words: OcrWord[], hits = findSecrets(line)): Box[] {
  if (!hits.length || !words.length) return [];
  const spans: { start: number; end: number; word: OcrWord }[] = [];
  let cursor = 0;
  for (const word of words) {
    const at = line.indexOf(word.text, cursor);
    const start = at >= 0 ? at : cursor;
    spans.push({ start, end: start + word.text.length, word });
    cursor = start + word.text.length;
  }
  const boxes: Box[] = [];
  for (const hit of hits) {
    const covered = spans.filter((s) => s.end > hit.start && s.start < hit.end).map((s) => s.word);
    if (!covered.length) continue;
    boxes.push(covered.reduce<Box>((a, w) => unionBox(a, w), covered[0]));
  }
  return mergeBoxes(boxes);
}

/** Combine overlapping redaction boxes so one secret isn't painted twice. */
export function mergeBoxes(boxes: Box[]): Box[] {
  const out: Box[] = [];
  for (const b of boxes) {
    const i = out.findIndex((o) => !(b.x + b.w < o.x || o.x + o.w < b.x || b.y + b.h < o.y || o.y + o.h < b.y));
    if (i >= 0) out[i] = unionBox(out[i], b);
    else out.push(b);
  }
  return out;
}

export function aspectRatio(a: Aspect): number | null {
  if (a === "16:9") return 16 / 9;
  if (a === "4:3") return 4 / 3;
  if (a === "1:1") return 1;
  return null;
}

export interface Layout {
  canvasW: number;
  canvasH: number;
  imgX: number;
  imgY: number;
  imgW: number;
  imgH: number;
  frameH: number;
}

/** Where the screenshot sits on the export canvas, including padding, frame and aspect. */
export function layoutShot(
  imgW: number,
  imgH: number,
  pad: Pad,
  aspect: Aspect,
  frame: boolean,
): Layout {
  const p = PAD_PX[pad];
  const frameH = frame ? Math.max(22, Math.round(imgH * 0.045)) : 0;
  const innerW = imgW;
  const innerH = imgH + frameH;
  let canvasW = innerW + p * 2;
  let canvasH = innerH + p * 2;
  const want = aspectRatio(aspect);
  if (want) {
    const have = canvasW / canvasH;
    if (have > want) canvasH = Math.round(canvasW / want);
    else canvasW = Math.round(canvasH * want);
  }
  const imgX = Math.round((canvasW - innerW) / 2);
  const imgY = Math.round((canvasH - innerH) / 2) + frameH;
  return { canvasW, canvasH, imgX, imgY, imgW, imgH, frameH };
}

export function shadowSpec(kind: Shadow): { blur: number; y: number; color: string } | null {
  if (kind === "soft") return { blur: 28, y: 14, color: "rgba(29,26,26,.22)" };
  if (kind === "deep") return { blur: 48, y: 22, color: "rgba(29,26,26,.38)" };
  return null;
}
