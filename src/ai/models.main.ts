// Model downloads, the buddy's side (loaded by main.ts from src/ai/*.main.ts). models.rs does
// the downloading; he says when it starts, has a coffee while it runs, and says when it's ready
// (or what went wrong). Settings → AI shows the progress.
import { emit, listen } from "@tauri-apps/api/event";

interface Ctx {
  buddy: { play: (name: string, args?: unknown, opts?: { force?: boolean }) => Promise<boolean>; actionName: string; hidden: boolean };
  ui: { say: (html: string, o?: Record<string, unknown>) => unknown };
  voice: { inCall: boolean };
}

import type { DlState } from "./aiplan";
export type { DlState } from "./aiplan";

const gb = (b: number) => (b / 1e9 >= 1 ? `${(b / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(b / 1e6))} MB`);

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
      c.ui.say(`Downloading ${names} (${gb(s.total - s.done)}). Carry on, I'll say when it's ready.`, { ms: 6000, key: "ai-dl" });
      void c.buddy.play("coffee", { text: "Downloading…", busy: true }, { force: false });
    }
    busy = s.busy;
    for (const p of s.packs) {
      if (p.state === "error" && p.error && !errs.has(p.id)) {
        errs.add(p.id);
        if (!quiet()) c.ui.say(`I couldn't download ${p.title}: ${p.error}. Settings → AI → Retry.`, { ms: 9000, key: "ai-dl" });
      } else if (p.state !== "error") errs.delete(p.id);
    }
  });

  void listen("ai:ready", () => {
    if (!quiet()) c.ui.say("Models downloaded. They load when needed; test them in Settings → AI.", { ms: 6000, key: "ai-dl" });
  });

  void emit("ai:dl-get");
}
