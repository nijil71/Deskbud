// Model downloads, the buddy's side (loaded by main.ts from src/ai/*.main.ts). models.rs does
// the downloading; he says when it starts, has a coffee while it runs, and says when it's ready
// (or what went wrong). Settings → AI shows the progress.
import { emit, listen } from "@tauri-apps/api/event";

interface Ctx {
  buddy: { play: (name: string, args?: unknown, opts?: { force?: boolean }) => Promise<boolean>; actionName: string; hidden: boolean };
  ui: { say: (html: string, o?: Record<string, unknown>) => unknown };
  voice: { inCall: boolean };
}

interface PackSt { id: string; title: string; size: number; done: number; state: string; needed: boolean; error: string | null }
export interface DlState { busy: boolean; paused: boolean; done: number; total: number; packs: PackSt[]; too_small: string[]; ram_mb: number }

const gb = (b: number) => (b / 1e9 >= 1 ? `${(b / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(b / 1e6))} MB`);
const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

export function init(ctx: object) {
  const c = ctx as Ctx;
  let busy = false;
  const quiet = () => c.voice.inCall || c.buddy.hidden;
  const errs = new Set<string>();

  void listen<DlState>("ai:dl", (e) => {
    const s = e.payload;
    if (s.busy && !busy && !quiet()) {
      const left = s.packs.filter((p) => p.needed && p.state !== "ready");
      const names = left.map((p) => p.title).join(", ").replace(/, ([^,]*)$/, " and $1");
      c.ui.say(`Downloading ${esc(names)} (${gb(s.total - s.done)}). Carry on, I'll say when it's ready.`, { ms: 6000, key: "ai-dl" });
      void c.buddy.play("coffee", { text: "Downloading… ☕", busy: true }, { force: false });
    }
    busy = s.busy;
    for (const p of s.packs) {
      if (p.state === "error" && p.error && !errs.has(p.id)) {
        errs.add(p.id);
        if (!quiet()) c.ui.say(`I couldn't download ${esc(p.title)}: ${esc(p.error)}. Settings → AI → Retry.`, { ms: 9000, key: "ai-dl" });
      } else if (p.state !== "error") errs.delete(p.id);
    }
  });

  void listen("ai:ready", () => {
    if (!quiet()) c.ui.say("All downloaded: the AI helpers you switched on are ready ✓", { ms: 6000, key: "ai-dl" });
  });

  void emit("ai:dl-get");
}
