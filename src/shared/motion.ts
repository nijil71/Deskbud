// Pure helpers for the five panel micro-interactions. DOM wiring lives next to the UI.

export const DUST_MS = 220;
export const SQUISH_MS = 520;
export const ODO_MS = 520;
export const CHIP_MS = 780;

/** The diary's own categories (see `categorize` in buddy/brain.ts), in the order the bar shows them. */
export const CAT_ORDER = ["code", "terminal", "browser", "office", "mail", "teams", "files", "video", "other"] as const;
export type CatId = (typeof CAT_ORDER)[number];

export const CAT_NAME: Record<CatId, string> = {
  code: "Coding", terminal: "Terminal", browser: "Browsing", office: "Documents",
  mail: "Mail", teams: "Teams", files: "Files", video: "Video", other: "Other",
};

export interface CatSlice { id: CatId; name: string; sec: number }

const catId = (id: string): CatId => (CAT_ORDER as readonly string[]).includes(id) ? id as CatId : "other";

/** A day's recorded categories, ready to draw. Under a minute would only say "0m". */
export function daySlices(cats: Record<string, number>): CatSlice[] {
  const sum = new Map<CatId, number>();
  for (const [id, sec] of Object.entries(cats)) sum.set(catId(id), (sum.get(catId(id)) ?? 0) + sec);
  return CAT_ORDER.flatMap((id) => {
    const sec = sum.get(id) ?? 0;
    return sec >= 60 ? [{ id, name: CAT_NAME[id], sec }] : [];
  });
}

type AppCats = Record<string, Record<string, number>>;

/** The apps behind one category. The same app can be in several (a browser: Browsing and Video). */
export function catApps(appCats: AppCats, id: CatId): Record<string, number> {
  const out: Record<string, number> = {};
  for (const [app, cats] of Object.entries(appCats)) {
    for (const [c, sec] of Object.entries(cats)) if (catId(c) === id) out[app] = (out[app] ?? 0) + sec;
  }
  return out;
}

/** Days from before apps were recorded per category (or only partly) can't be filtered. */
export function canFilter(cats: Record<string, number>, appCats?: AppCats): boolean {
  if (!appCats) return false;
  const add = (o: Record<string, number>) => Object.values(o).reduce((n, x) => n + x, 0);
  const all = add(cats);
  return all > 0 && Object.values(appCats).reduce((n, c) => n + add(c), 0) >= all * 0.95;
}

/** Short format chip from a file name: PNG, PDF, ZIP, MP4, or FILE. */
export function formatChip(name: string): string {
  const base = name.split(/[\\/]/).pop() ?? name;
  const dot = base.lastIndexOf(".");
  const ext = dot < 0 ? "" : base.slice(dot + 1).toUpperCase();
  if (ext === "JPEG") return "JPG";
  if (ext === "MARKDOWN") return "MD";
  return /^[\p{L}\p{N}]{1,5}$/u.test(ext) ? ext : "FILE";
}

/** What to call the things just dropped: links, text and folders have no format. */
export function dropLabels(kind: string, names: string[]): string[] {
  if (kind === "link") return ["LINK"];
  if (kind === "snippet") return ["TEXT"];
  if (kind === "folder") return ["FOLDER"];
  return names.length ? names.map(formatChip) : ["FILE"];
}

export interface BurstChip { label: string; dx: number; dy: number; r: number }

/** Short arcs that stay inside a box of `maxX` × `maxY` (half-width / upward room). */
export function burstOffsets(labels: string[], maxX = 108, maxY = 42): BurstChip[] {
  const n = Math.max(1, Math.min(5, labels.length));
  const used = labels.slice(0, n);
  const gap = Math.min(52, Math.max(36, (maxX * 2) / Math.max(1, n)));
  return used.map((label, i) => {
    const dx = Math.round((i - (n - 1) / 2) * gap);
    const dy = -Math.round(Math.min(maxY, 28 + (i % 2) * 8));
    const r = Math.round((i - (n - 1) / 2) * 7);
    return { label, dx: Math.max(-maxX, Math.min(maxX, dx)), dy, r };
  });
}

export function chipsForDrop(labels: string[]): BurstChip[] {
  const uniq = [...new Set(labels)];
  return burstOffsets(uniq.length ? uniq : ["FILE"]);
}

/** Stagger for folding a stack: bottom card first when tucking, top card first when opening. */
export function foldDelay(index: number, count: number, tuck: boolean, step = 45): number {
  const i = Math.max(0, index);
  const n = Math.max(1, count);
  return (tuck ? n - 1 - i : i) * step;
}

export interface ReelMove { to: number; settle: number; jump: boolean }

/** Where a digit's reel (0–9 twice) goes next, from where it is heading now (0–19). It only rolls up,
 *  9 → 10 for a 0, and `settle` is the same digit on the first half. No room left: jump there. */
export function reelMove(at: number, next: number): ReelMove {
  let to = Math.floor(at / 10) * 10 + next;
  if (to < at) to += 10;
  return to > 19 ? { to: next, settle: next, jump: true } : { to, settle: next, jump: false };
}

export function odoDigits(text: string): { ch: string; digit: boolean }[] {
  return [...text].map((ch) => ({ ch, digit: ch >= "0" && ch <= "9" }));
}

export const DUST_VARS = ["--ink", "--muted", "--soft", "--accent"] as const;

export function dustPalette(read: (name: string) => string): string[] {
  const cols = DUST_VARS.map((v) => read(v).trim()).filter(Boolean);
  return cols.length ? cols : ["currentColor"];
}

export function tuckLabel(n: number): string {
  return n === 1 ? "1 item tucked away" : `${n} items tucked away`;
}
