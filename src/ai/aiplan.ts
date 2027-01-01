// The AI helpers as plain data and pure functions (no DOM, no Tauri), shared by Settings → AI
// (ai.panel.ts) and the welcome window's step (ai.welcome.ts), and checked by aiplan.test.ts:
//  • each helper: what it does, what it reads, its hotkey
//  • what switching a set of them on downloads, and the memory it uses while working
//  • the welcome step's lines, and how picking them changes the settings (only what you changed)
import type { AiCfg } from "./aicfg.ts";

export type FeatureId = "writing" | "fix_in_place" | "autofix" | "tidy" | "find" | "phone" | "talk" | "prewarm";

export interface Feature {
  id: FeatureId;
  icon: string;
  title: string;
  /** ({{id}} is a hotkey: show it with withKeys) */
  text: string;
  /** the longer story: what it reads, what it takes over */
  more: string;
  experimental?: boolean;
  /** only means something with another one on */
  needs?: FeatureId[];
}

export const FEATURES: Feature[] = [
  { id: "writing", icon: "pencil", title: "Text actions", text: "Select text, press {{kbd:writing}}: rephrase it, make it polite or shorter, explain or summarise it.",
    more: "The model only sees the text you selected, when you press the keys." },
  { id: "fix_in_place", icon: "check", title: "Fix where I'm typing", text: "{{kbd:fix}} fixes the spelling and grammar of the box you're typing in.",
    more: "While it's on, {{fix}} is taken from other apps (Outlook uses Ctrl+Alt+F to forward as an attachment). You can change it in Hotkeys." },
  { id: "autofix", icon: "zap", title: "Fix typos as I type", text: "Obvious typos, fixed as you type. No download: it uses Windows' spell checker.",
    more: "It looks at the word you just typed, in memory only. {{autofix}} switches it off and on. Deskbud's own windows and password boxes are skipped." },
  { id: "tidy", icon: "folder", title: "Tidy folders with AI", text: "When no rule fits a file, the model reads it and picks where it goes.",
    more: "It reads the start of each file it sorts (pictures too, with the picture reader), only when you tidy." },
  { id: "find", icon: "search", title: "Find anything", text: "Reads your documents and pictures while you're away, so you can search them by what's in them.",
    more: "Its index stays on this PC. It reads your Documents, Desktop, Downloads and Pictures; files with secret-sounding names (passwords, keys) are skipped." },
  { id: "phone", icon: "phone", title: "Phone assistant", text: "Does what you ask from Telegram, voice notes too: send a file, look something up, run an app.", experimental: true,
    more: "Needs your Telegram bot (Settings → Phone). Only your own chat is obeyed, and it asks you before anything risky. Remote desktop windows are never touched." },
  { id: "talk", icon: "mic", title: "“Hey buddy”", text: "Call him and say what you want: open an app, search, type, play a video, set a timer. Or hold {{kbd:talk}}.", experimental: true,
    more: "English for now. Your voice is understood on this PC: it's never saved or sent, and the microphone is let go while you're in a call. With the phone assistant on too, harder requests go to its model. Remote desktop windows are never touched." },
  { id: "prewarm", icon: "coffee", title: "Start the writing model early", text: "Loads it while you type, so the first answer comes sooner.", experimental: true, needs: ["writing", "fix_in_place"],
    more: "It learns which apps you use text actions in, and warms up there. Uses memory while it waits." },
];

// ------------------------------------------------------------------ downloads and memory

export interface PackSt { id: string; title: string; source: string; license: string; size: number; done: number; state: string; needed: boolean; error: string | null }
export interface Need { packs: string[]; too_small: boolean; requiredBytes?: number }
export interface ModelStorage {
  freeBytes: number | null;
  requiredBytes: number;
  remainingBytes: number;
  directory: string;
}

export interface DlState {
  storage?: ModelStorage;
  busy: boolean; paused: boolean; done: number; total: number;
  packs: PackSt[]; too_small: string[]; ram_mb: number;
  /** what each switch would download on its own (models.rs needs) */
  needs: Partial<Record<FeatureId, Need>>;
}

/** What turning these on downloads (only what isn't here) and the packs involved. */
export function downloadFor(ids: FeatureId[], dl: DlState): { bytes: number; packs: string[]; tooSmall: FeatureId[] } {
  const packs = new Set<string>();
  const tooSmall: FeatureId[] = [];
  for (const id of ids) {
    const n = dl.needs[id];
    if (!n) continue;
    if (n.too_small) tooSmall.push(id);
    else n.packs.forEach((p) => packs.add(p));
  }
  const missing = dl.packs.filter((p) => packs.has(p.id) && p.state !== "ready");
  return { bytes: missing.reduce((a, p) => a + p.size - Math.min(p.done, p.size), 0), packs: [...packs], tooSmall };
}

/** About how much memory the models take while they work, in GB (0: none). */
export function memoryFor(packs: string[]): number {
  const ears = packs.includes("ears") ? 1 : 0;
  // Deskbud Mind ~1.7 GB while it works, its picture reader ~0.7 more, the search model ~0.6
  if (!packs.includes("mind")) return ears;
  return ears + 2 + (packs.includes("eyes") ? 0.5 : 0) + (packs.includes("search") ? 0.5 : 0);
}

export const size = (b: number) => (b <= 0 ? "0 MB" : b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(b / 1e6))} MB`);

/** "1.3 GB download · about 2 GB of memory while it works", for a set of switches. */
export function costLine(ids: FeatureId[], dl: DlState): string {
  if (!ids.length) return "";
  const d = downloadFor(ids, dl);
  const mem = memoryFor(d.packs);
  const parts = [d.bytes ? `${size(d.bytes)} download` : d.packs.length ? "Already downloaded" : "No download"];
  if (mem) parts.push(`about ${mem} GB of memory while it works`);
  return parts.join(" · ");
}

// ------------------------------------------------------------------ the welcome step

export type AiId = "writing" | "autofix" | "tidy" | "find" | "phone" | "talk";

export const AI_CARDS: { id: AiId; ask: string; title: string; text: string; features: FeatureId[]; experimental?: boolean }[] = [
  { id: "autofix", ask: "Fix my typos as I type", title: "Fix typos as I type", text: "Uses Windows' own spell checker. Nothing to download.", features: ["autofix"] },
  { id: "writing", ask: "Rewrite text I've selected", title: "Writing help", text: "Rephrase, shorten or fix it, in any app.", features: ["writing", "fix_in_place"] },
  { id: "tidy", ask: "Tidy my folders", title: "Tidy folders", text: "I put each file where it belongs. One click undoes it all.", features: ["tidy"] },
  { id: "find", ask: "Find a file by what's in it", title: "Find anything", text: "I read your documents and pictures while you're away, so you can search them.", features: ["find"] },
  { id: "phone", ask: "Answer me on my phone", title: "Phone assistant", text: "You ask in Telegram, so those messages go through Telegram.", features: ["phone"], experimental: true },
  { id: "talk", ask: "Listen for “Hey buddy”", title: "“Hey buddy”", text: "Say it, then what you want, in English. Your voice stays on this PC.", features: ["talk"], experimental: true },
];

/** Which cards today's settings amount to (none while AI is off): Continue without touching
 *  anything changes nothing. */
export function aiFrom(c: AiCfg): Set<AiId> {
  const s = new Set<AiId>();
  if (!c.on) return s;
  for (const card of AI_CARDS) if (card.features.some((f) => c[f as keyof AiCfg])) s.add(card.id);
  return s;
}

/** The change to send (setAi) for the cards picked, only for the cards changed from `from`.
 *  Picking anything switches AI on; it's never switched off here (Settings → AI does that). */
export function applyAi(picked: Set<AiId>, from: Set<AiId>): Partial<AiCfg> {
  const patch: Partial<Record<FeatureId | "on", boolean>> = {};
  for (const card of AI_CARDS) {
    if (picked.has(card.id) === from.has(card.id)) continue;
    for (const f of card.features) patch[f] = picked.has(card.id);
  }
  if ([...picked].some((id) => !from.has(id))) patch.on = true;
  return patch as Partial<AiCfg>;
}

/** The welcome window's last screen: one line, or none if nothing is picked. */
export function aiSummary(picked: Set<AiId>, dl: DlState | null): string {
  if (!picked.size) return "";
  const names = AI_CARDS.filter((c) => picked.has(c.id)).map((c) => c.title);
  const list = names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}` : names[0];
  const ids = AI_CARDS.filter((c) => picked.has(c.id)).flatMap((c) => c.features);
  const bytes = dl ? downloadFor(ids, dl).bytes : 0;
  return bytes ? `${list}, with its model downloading in the background (${size(bytes)})` : `${list}, on this PC`;
}
