// Pure helpers for the five panel micro-interactions. DOM wiring lives next to the UI.

export const DUST_MS = 220;
export const SQUISH_MS = 520;
export const ODO_MS = 520;
export const FOLD_MS = 440;
export const CHIP_MS = 780;

export const CAT_ORDER = ["code", "terminal", "browser", "office", "mail", "teams", "files", "video", "other"] as const;
export type CatId = (typeof CAT_ORDER)[number];

export const CAT_NAME: Record<CatId, string> = {
  code: "Coding", terminal: "Terminal", browser: "Browser", office: "Docs",
  mail: "Mail", teams: "Calls", files: "Files", video: "Video", other: "Other",
};

export interface CatSlice {
  id: CatId;
  name: string;
  sec: number;
  apps: [string, number][];
}

/** Friendly app name → the same coarse buckets the diary already uses. */
export function appCategory(app: string): CatId {
  const a = app.toLowerCase();
  if (/vs code|cursor|visual studio|intellij|pycharm|rider|webstorm|sublime|notepad\+\+|claude|chatgpt|windsurf|zed|android studio/.test(a)) return "code";
  if (/terminal|powershell|command prompt/.test(a)) return "terminal";
  if (/chrome|edge|firefox|brave|opera|arc|vivaldi/.test(a)) return "browser";
  if (/word|excel|powerpoint|onenote|acrobat|notion|obsidian/.test(a)) return "office";
  if (/outlook|thunderbird/.test(a)) return "mail";
  if (/teams|zoom|slack|discord|webex|skype|whatsapp|telegram|signal/.test(a)) return "teams";
  if (/file explorer|desktop/.test(a)) return "files";
  if (/vlc|media player|spotify|youtube/.test(a)) return "video";
  return "other";
}

/** Group a day's apps into category slices that add up to the tracked app time. */
export function groupDayCats(apps: Record<string, number>, cats: Record<string, number> = {}): CatSlice[] {
  const buckets = new Map<CatId, { sec: number; apps: [string, number][] }>();
  const add = (id: CatId, sec: number, app?: string) => {
    if (sec < 1) return;
    const b = buckets.get(id) ?? { sec: 0, apps: [] };
    b.sec += sec;
    if (app) b.apps.push([app, sec]);
    buckets.set(id, b);
  };
  const appEntries = Object.entries(apps).filter(([, s]) => s >= 1);
  if (appEntries.length) {
    for (const [app, sec] of appEntries) add(appCategory(app), sec, app);
  } else {
    for (const [id, sec] of Object.entries(cats)) {
      const key = (CAT_ORDER as readonly string[]).includes(id) ? id as CatId : "other";
      add(key, sec);
    }
  }
  return CAT_ORDER.flatMap((id) => {
    const b = buckets.get(id);
    if (!b || b.sec < 1) return [];
    b.apps.sort((a, c) => c[1] - a[1]);
    return [{ id, name: CAT_NAME[id], sec: b.sec, apps: b.apps.slice(0, 6) }];
  });
}

export function catTotal(slices: CatSlice[]): number {
  return slices.reduce((n, s) => n + s.sec, 0);
}

/** Short format chip from a file name: PNG, PDF, ZIP, MP4, or FILE. */
export function formatChip(name: string): string {
  const base = name.split(/[\\/]/).pop() ?? name;
  const dot = base.lastIndexOf(".");
  if (dot < 0 || dot === base.length - 1) return "FILE";
  let ext = base.slice(dot + 1).toUpperCase().replace(/[^A-Z0-9]/g, "");
  if (ext === "JPEG") ext = "JPG";
  if (ext === "MARKDOWN") ext = "MD";
  if (!ext) return "FILE";
  return ext.slice(0, 4);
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
    return { label: used[i]!, dx: Math.max(-maxX, Math.min(maxX, dx)), dy, r };
  });
}

export function chipsForDrop(names: string[]): BurstChip[] {
  const labels = [...new Set(names.map(formatChip))];
  if (!labels.length) labels.push("FILE");
  return burstOffsets(labels);
}

/** Stagger for folding a stack: bottom card first when tucking, top card first when opening. */
export function foldDelay(index: number, count: number, tuck: boolean, step = 45): number {
  const i = Math.max(0, index);
  const n = Math.max(1, count);
  return (tuck ? n - 1 - i : i) * step;
}

export interface ReelMove { from: number; to: number; wrap: boolean }

/** Next reel position. A 9 rolling to 0 keeps moving up through 10 instead of spinning back. */
export function reelMove(prev: number, next: number): ReelMove {
  const a = ((prev % 10) + 10) % 10;
  const b = ((next % 10) + 10) % 10;
  if (b < a) return { from: a, to: b + 10, wrap: true };
  return { from: a, to: b, wrap: false };
}

export function odoDigits(text: string): { ch: string; digit: boolean }[] {
  return [...text].map((ch) => ({ ch, digit: ch >= "0" && ch <= "9" }));
}

/** Same-length digit strings: which columns actually change. */
export function digitDiff(prev: string, next: string): number[] {
  const n = Math.max(prev.length, next.length);
  const out: number[] = [];
  for (let i = 0; i < n; i++) {
    if ((prev[i] ?? "") !== (next[i] ?? "")) out.push(i);
  }
  return out;
}

export const DUST_VARS = ["--ink", "--muted", "--soft", "--accent"] as const;

export function dustPalette(read: (name: string) => string): string[] {
  const cols = DUST_VARS.map((v) => read(v).trim()).filter(Boolean);
  return cols.length ? cols : ["currentColor"];
}

export function tuckLabel(n: number): string {
  return n === 1 ? "1 item tucked away" : `${n} items tucked away`;
}
