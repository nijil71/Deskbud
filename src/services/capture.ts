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
  kind: "key" | "email" | "phone" | "ip" | "url" | "env" | "jwt" | "bearer" | "card";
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
export type Aspect = "auto" | "16:9" | "4:3" | "1:1" | "4:5";

/** Space around the picture, as a share of its size: a small snip and a whole screen get the same look. */
const PAD_K: Record<Pad, number> = { none: 0, s: 0.05, m: 0.09, l: 0.15 };
const mean = (w: number, h: number) => (w + h) / 2;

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

// (OCR reads "example. com" now and then)
const EMAIL = /[A-Z0-9._%+-]+@[A-Z0-9-]+(?:\.\s?[A-Z0-9-]+)*\.\s?[A-Z]{2,}/gi;
const IPV4 = /\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b/g;
// (never inside a longer word or number: half of a key isn't a phone)
const PHONE = /(?<![\w+])(?:\+?\d{1,3}[\s.-]?)?(?:\(?\d{3}\)?[\s.-]?)\d{3}[\s.-]?\d{4}(?!\w)/g;
// "+44 20 7946 0958", "+91 98765 43210"; then without the country: "98765 43210", "020 7946 0958"
const PHONE_INTL = /(?<![\w+])\+\d{1,3}(?:[\s().-]*\d){6,13}(?!\w)/g;
const PHONE_HOME = /(?<![\w+.-])(?:\d{5}[\s-]\d{5}|0\d{1,4}(?:[\s/-]\d{2,4}){2,4})(?![\w.-])/g;
const IPV6 = /(?<![\w:])(?:(?:[0-9a-f]{1,4}:){7}[0-9a-f]{1,4}|(?:[0-9a-f]{1,4}:){1,6}(?::[0-9a-f]{1,4}){1,6})(?![\w:])/gi;
const CARD = /(?<![\w-])\d(?:[ -]?\d){12,18}(?![\w-])/g;
const JWT = /\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b/g;
const BEARER = /\bBearer\s+[A-Za-z0-9._\-+/=]{12,}/gi;
const URL_CRED = /\b[a-z][a-z0-9+.-]*:\/\/[^\s/:@]+:[^\s/@]+@[^\s]+/gi;
// What a secret is called, whatever comes before or after it: DB_PASSWORD, "accessToken", AWS_SECRET_ACCESS_KEY.
// Not tokenCount. (Windows' OCR often reads _ as a space.) Passwords in other languages, too.
const NAME = "(?:api[ _-]?key|token|secret|password|passwd|pwd|passphrase|passcode|access[ _-]?key|private[ _-]?key|credentials?|auth|authorization"
  + "|passwort|kennwort|contraseña|mot de passe|senha|wachtwoord|parola|hasło|lösenord|пароль|şifre|密码|密碼|パスワード|비밀번호|पासवर्ड)";
// Everything after it on that line: a password can have spaces, and OCR puts some into long keys.
const ENV_LINE = new RegExp(`${NAME}(?:[_-][A-Za-z0-9]+| (?:key|value|token|secret|hash))*["'\`]?\\s*(?:=>|[=:：])\\s*(?:"([^"]{4,})"|'([^']{4,})'|(\\S.{2,}\\S))`, "gi");
// (code, not a value: what follows is looked at on its own)
const PLAIN_VALUE = /^(?:(?:null|true|false|none|undefined|string|number|boolean)\b|[{[(](?:\s|$))/i;
// "password hunter2222", "PIN is 48213"
const SPOKEN = /(?<!\w)(?:password|passcode|passwort|pin|pwd)\s+(?:is\s+)?((?=\S*\d)\S{4,})/gi;
// a long run of mixed letters and digits is a key, whoever made it (not a UUID or a git commit: those have no capitals)
const RANDOM = /(?<![\w/+=-])(?=[\w+=-]*[a-z])(?=[\w+=-]*[A-Z])(?=[\w+=-]*\d)[\w+=-]{32,}/g;
const PREFIXED = new RegExp(`\\b(?:${PREFIXES.map((p) => p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})[A-Za-z0-9_\\-]{8,}`, "g");

function pushHit(out: SecretHit[], hit: SecretHit) {
  if (hit.end <= hit.start) return;
  if (out.some((h) => !(hit.end <= h.start || hit.start >= h.end) && h.kind === hit.kind)) return;
  out.push(hit);
}

/** The check digit every payment card has, so an order number isn't taken for one. */
function luhn(s: string): boolean {
  const d = [...s.replace(/\D/g, "")].reverse().map(Number);
  return new Set(d).size > 1 && d.reduce((n, x, i) => n + (i % 2 ? (x * 2 > 9 ? x * 2 - 9 : x * 2) : x), 0) % 10 === 0;
}

/** Every line of a picture: also a private key, which goes on for many lines. */
export function findSecretsInLines(lines: string[]): SecretHit[][] {
  let key = false;
  return lines.map((text) => {
    const begins = /BEGIN[A-Z0-9 ]*PRIVATE ?KEY/i.test(text), ends = /END[A-Z0-9 ]*PRIVATE ?KEY/i.test(text);
    // (its last line may be cut off or misread: anything with ordinary words ends it, too)
    if (key && !begins && !ends && !/^[\w+/=\s.:,-]+$/.test(text) || key && /^(?:[A-Za-z]{1,12} ){3,}/.test(text) && !begins && !ends) key = false;
    if (!key && !begins && !ends) return findSecrets(text);
    key = !ends;
    return [{ kind: "key", text: "Private key", start: 0, end: text.length }];
  });
}

/** Sensitive spans in a line of OCR (or any) text. Ordinary code identifiers are left alone. */
export function findSecrets(text: string): SecretHit[] {
  const out: SecretHit[] = [];
  const scan = (re: RegExp, kind: SecretHit["kind"], group = false) => {
    re.lastIndex = 0;
    let m: RegExpExecArray | null;
    while ((m = re.exec(text))) {
      const raw = group ? m.slice(1).find(Boolean) : m[0];
      if (!raw) continue;
      const start = group ? m.index + m[0].lastIndexOf(raw) : m.index;
      if (kind === "env" && PLAIN_VALUE.test(raw)) { re.lastIndex = start; continue; }
      pushHit(out, { kind, text: raw, start, end: start + raw.length });
    }
  };
  scan(JWT, "jwt");
  scan(BEARER, "bearer");
  scan(PREFIXED, "key");
  scan(ENV_LINE, "env", true);
  scan(SPOKEN, "env", true);
  scan(RANDOM, "key");
  scan(EMAIL, "email");
  scan(URL_CRED, "url");
  scan(IPV4, "ip");
  scan(IPV6, "ip");
  scan(CARD, "card");
  scan(PHONE_INTL, "phone");
  scan(PHONE, "phone");
  scan(PHONE_HOME, "phone");
  return out
    .filter((h) => h.kind !== "card" || luhn(h.text))
    .filter((h) => h.kind !== "ip" || /\d/.test(h.text))
    .filter((h) => h.kind !== "phone" || !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(text.trim()))
    .filter((h) => h.kind !== "phone" || (h.text.replace(/\D/g, "").length >= 9 && h.text.replace(/\D/g, "").length <= 15))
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
  return coversForLine(line, words, hits).map((c) => c.box);
}

/** The same, each box with what it covers. Secrets that share words share a box. */
export function coversForLine(line: string, words: OcrWord[], hits = findSecrets(line)): { box: Box; label: string }[] {
  if (!hits.length || !words.length) return [];
  const spans: { start: number; end: number; word: OcrWord }[] = [];
  let cursor = 0;
  for (const word of words) {
    const at = line.indexOf(word.text, cursor);
    const start = at >= 0 ? at : cursor;
    spans.push({ start, end: start + word.text.length, word });
    cursor = start + word.text.length;
  }
  const out: { box: Box; label: string }[] = [];
  for (const hit of hits) {
    const at = spans.filter((s) => s.end > hit.start && s.start < hit.end).map((s) => s.word);
    // (can't tell which words it was: the whole line, rather than none of it)
    const covered = at.length ? at : words;
    const w0 = covered[0];
    let box = covered.reduce<Box>((a, w) => unionBox(a, w), { x: w0.x, y: w0.y, w: w0.w, h: w0.h }), label = hit.text;
    for (let i = out.length - 1; i >= 0; i--) {
      if (mergeBoxes([out[i].box, box]).length > 1) continue;
      box = unionBox(out[i].box, box);
      if (out[i].label.length > label.length) label = out[i].label;
      out.splice(i, 1);
    }
    out.push({ box, label });
  }
  return out;
}

/** The same secret found in two readings of a picture is one cover: big enough for both. */
export function joinCovers<T extends { box: Box; label: string }>(covers: T[]): T[] {
  const out: T[] = [];
  for (const c of covers) {
    const i = out.findIndex(({ box: o }) => {
      const w = Math.min(o.x + o.w, c.box.x + c.box.w) - Math.max(o.x, c.box.x), h = Math.min(o.y + o.h, c.box.y + c.box.h) - Math.max(o.y, c.box.y);
      return w > 0 && h > 0 && w * h > 0.4 * Math.min(o.w * o.h, c.box.w * c.box.h);
    });
    if (i < 0) out.push(c);
    else out[i] = { ...out[i], box: unionBox(out[i].box, c.box) };
  }
  return out;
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
  if (a === "4:5") return 4 / 5;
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
  /** the card: the picture with its window bar and evened edges */
  cardX: number;
  cardY: number;
  cardW: number;
  cardH: number;
}

/** How much bigger a copied or saved picture is: 2×, less for a huge one (the clipboard takes 8192 px a side). */
export function exportScale(lay: { canvasW: number; canvasH: number }): number {
  return Math.min(2, 8192 / Math.max(1, lay.canvasW, lay.canvasH));
}

/** Where the screenshot sits on the export canvas, including padding, frame and aspect.
 *  `trim`: plain space cut from its sides, with the even space `m` put there instead. */
export function layoutShot(
  imgW: number,
  imgH: number,
  pad: Pad,
  aspect: Aspect,
  frame: boolean,
  trim: { l: number; t: number; r: number; b: number; m: number } | null = null,
): Layout {
  const cardW = trim ? imgW - trim.l - trim.r + trim.m * 2 : imgW, inH = trim ? imgH - trim.t - trim.b + trim.m * 2 : imgH;
  const p = pad === "none" ? 0 : Math.max(16, Math.round(mean(cardW, inH) * PAD_K[pad]));
  const frameH = frame ? Math.round(Math.max(22, Math.min(44, mean(cardW, inH) * 0.045))) : 0;
  const cardH = inH + frameH;
  let canvasW = cardW + p * 2;
  let canvasH = cardH + p * 2;
  const want = aspectRatio(aspect);
  if (want) {
    const have = canvasW / canvasH;
    if (have > want) canvasH = Math.round(canvasW / want);
    else canvasW = Math.round(canvasH * want);
  }
  const cardX = Math.round((canvasW - cardW) / 2), cardY = Math.round((canvasH - cardH) / 2);
  return {
    canvasW, canvasH, imgW, imgH, frameH, cardX, cardY, cardW, cardH,
    imgX: cardX + (trim ? trim.m - trim.l : 0), imgY: cardY + frameH + (trim ? trim.m - trim.t : 0),
  };
}

export function radiusPx(r: Radius, w: number, h: number): number {
  return (r / 16) * Math.max(8, Math.min(26, mean(w, h) * 0.02));
}

export function shadowsFor(kind: Shadow, w: number, h: number): { blur: number; y: number; color: string }[] {
  if (kind === "none") return [];
  const k = Math.max(0.5, Math.min(3, mean(w, h) / 600)), deep = kind === "deep";
  return [
    { blur: (deep ? 70 : 46) * k, y: (deep ? 30 : 18) * k, color: `rgba(20,14,14,${deep ? 0.42 : 0.24})` },
    { blur: 6 * k, y: 2 * k, color: `rgba(20,14,14,${deep ? 0.24 : 0.14})` },
  ];
}
