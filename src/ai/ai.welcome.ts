// The welcome window's "AI helpers" step (loaded by welcome.ts through its extra-steps hook, from
// src/ai/*.welcome.ts). Optional: it starts on what you have (nothing, the first time), and
// Continue with nothing ticked ("Not now") changes nothing. Below the lines, a live one says what
// the picked ones download and the memory they use. Saved with the rest at the end (setAi), and the
// download then starts in the background (models.rs); the buddy says when it's ready.
import { emit, listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { pickList, wirePicks } from "../welcome/picks";
import { onAiCfg, setAi } from "./aicfg";
import { AI_CARDS, aiFrom, applyAi, aiSummary, costLine, downloadFor, type AiId, type DlState } from "./aiplan";

/** what he acts out for each line */
const ACTS: Record<AiId, [string, unknown?]> = {
  writing: ["typeAlong"], autofix: ["typeAlong"], tidy: ["holdUp", { prop: "box", dur: 60 }], find: ["think"], phone: ["holdSign", { text: "on it", dur: 60 }], talk: ["wave"],
};

interface Ctx {
  act: (name: string, args?: unknown) => void;
  rest: () => void;
  footer: () => void;
}

export function step(ctx: Ctx) {
  let picked = new Set<AiId>();
  let from = new Set<AiId>();
  let touched = false;
  let dl: DlState | null = null;
  let phone = false;
  let el: HTMLElement | null = null;
  /** a model of your own that isn't on this PC (Settings → AI) */
  let cloud = false;

  // what you have now (the first answer is the real one; before it everything reads as off)
  onAiCfg((c) => {
    cloud = Object.values(c.models ?? {}).some((m) => m?.kind === "cloud");
    if (touched) return;
    from = aiFrom(c);
    picked = new Set(from);
    draw();
  });
  void listen<DlState>("ai:dl", (e) => { dl = e.payload; draw(); });
  void emit("ai:dl-get");
  // the phone assistant only once Telegram is linked (Settings → Phone)
  void invoke<{ linked: boolean }>("tg_status").then((t) => { phone = !!t?.linked; draw(); }).catch(() => {});

  const cards = () => AI_CARDS.filter((c) => c.id !== "phone" || phone || picked.has("phone"));
  const tooSmall = (id: AiId) => !!dl && downloadFor(AI_CARDS.find((c) => c.id === id)!.features, dl).tooSmall.length > 0;

  const cost = () => {
    if (!picked.size || !dl) return "";
    const line = costLine(AI_CARDS.filter((c) => picked.has(c.id)).flatMap((c) => c.features), dl);
    return /^\d/.test(line) ? `${line}. It downloads while you carry on.` : `${line}.`;
  };
  const sub = () => (cloud ? "It's AI, on the model you set in Settings → AI. "
    : cards().some((c) => c.id === "phone") ? "It's AI that runs on this PC. Only the phone one goes online. "
    : "It's AI that runs on this PC. Nothing you write or open is sent anywhere. ") + "Tick none and nothing is downloaded.";

  const rows = () => cards().map((c) => {
    const small = tooSmall(c.id);
    return { id: c.id, ask: c.ask, on: picked.has(c.id), off: small && !picked.has(c.id), note: small ? "needs 6 GB of RAM" : c.experimental ? "experimental" : "" };
  });
  let drawn = "";
  const list = () => { drawn = JSON.stringify(rows().map((r) => [r.id, r.off, r.note])); return pickList("AI helpers", rows()); };

  function draw() {
    if (!el?.isConnected) return;
    // redrawn only when the lines themselves change: a download's progress mustn't take your place
    if (JSON.stringify(rows().map((r) => [r.id, r.off, r.note])) !== drawn) { el.querySelector("#aiList")!.innerHTML = list(); wire(); }
    el.querySelectorAll<HTMLButtonElement>(".goal").forEach((c) => c.setAttribute("aria-pressed", String(picked.has(c.dataset.id as AiId))));
    el.querySelector("#aiCost")!.textContent = cost();
    const s = el.querySelector(".sub");
    if (s && s.textContent !== sub()) s.textContent = sub();
    ctx.footer();
  }

  function wire() {
    if (el) wirePicks<AiId>(el, {
      tell: (id) => AI_CARDS.find((c) => c.id === id)!.text,
      act: (id) => { const [n, a] = ACTS[id]; ctx.act(n, a); },
      rest: ctx.rest,
      toggle: (id) => {
        touched = true;
        if (!picked.delete(id)) picked.add(id);
        draw();
        return picked.has(id);
      },
    });
  }

  return {
    id: "ai",
    title: () => `Want help with writing and files?`,
    sub,
    body: () => `<div id="aiList">${list()}</div>
      <p class="small" id="aiCost" aria-live="polite">${cost()}</p>`,
    bind: (root: HTMLElement) => { el = root; wire(); draw(); },
    enter: () => ctx.act("think"),
    next: () => (picked.size ? "Continue" : "Not now"),
    summary: () => {
      const t = aiSummary(picked, dl);
      return t ? [t] : [];
    },
    save: async () => {
      const patch = applyAi(picked, from);
      if (Object.keys(patch).length) setAi(patch);
    },
  };
}
