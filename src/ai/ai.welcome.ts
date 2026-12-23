// The welcome window's "AI helpers" step (loaded by welcome.ts through its extra-steps hook, from
// src/ai/*.welcome.ts). Optional: it starts on what you have (nothing, the first time), and
// Continue with nothing picked ("Not now") changes nothing. Below the cards, a live line says what
// the picked ones download and the memory they use. Saved with the rest at the end (setAi), and the
// download then starts in the background (models.rs); the buddy says when it's ready.
import { emit, listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { icon } from "../shared/icons";
import { onAiCfg, setAi } from "./aicfg";
import { AI_CARDS, aiFrom, applyAi, aiSummary, costLine, downloadFor, type AiId, type DlState } from "./aiplan";

/** what he acts out as a card is picked */
const ACTS: Record<AiId, [string, unknown?]> = {
  writing: ["typeAlong"], autofix: ["typeAlong"], tidy: ["holdUp", { prop: "box", dur: 60 }], find: ["think"], phone: ["holdSign", { text: "📱 on it", dur: 60 }], talk: ["wave"],
};

interface Ctx {
  act: (name: string, args?: unknown) => void;
  rest: () => void;
  footer: () => void;
  check: string;
}

export function step(ctx: Ctx) {
  let picked = new Set<AiId>();
  let from = new Set<AiId>();
  let touched = false;
  let dl: DlState | null = null;
  let phone = false;
  let el: HTMLElement | null = null;

  // what you have now (the first answer is the real one; before it everything reads as off)
  onAiCfg((c) => {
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
    if (!picked.size) return "Nothing picked: no AI, nothing downloaded. You can switch it on any time in Settings → AI.";
    if (!dl) return "";
    return costLine(AI_CARDS.filter((c) => picked.has(c.id)).flatMap((c) => c.features), dl) + ". It downloads in the background while you carry on.";
  };

  function draw() {
    if (!el?.isConnected) return;
    const g = el.querySelector<HTMLElement>(".goals");
    if (g && g.children.length !== cards().length) {
      g.outerHTML = grid();
      wire();
    }
    el.querySelectorAll<HTMLButtonElement>(".goal").forEach((c) => {
      const id = c.dataset.id as AiId;
      c.setAttribute("aria-pressed", String(picked.has(id)));
      const small = tooSmall(id);
      c.disabled = small && !picked.has(id);
      const note = c.querySelector("small")!;
      note.textContent = small ? "Needs 6 GB of RAM" : AI_CARDS.find((x) => x.id === id)!.text;
    });
    const p = el.querySelector("#aiCost");
    if (p) p.textContent = cost();
    ctx.footer();
  }

  const grid = () => `<div class="goals" role="group" aria-label="AI helpers">${cards().map((c) => `
    <button class="goal" data-id="${c.id}" aria-pressed="${picked.has(c.id)}">
      <span class="gi">${icon(c.icon)}<span class="tick">${ctx.check}</span></span>
      <b>${c.title}${c.experimental ? `<em class="found">Experimental</em>` : ""}</b>
      <small>${c.text}</small>
    </button>`).join("")}</div>`;

  function wire() {
    el?.querySelectorAll<HTMLButtonElement>(".goal").forEach((c) => (c.onclick = () => {
      const id = c.dataset.id as AiId;
      touched = true;
      if (picked.has(id)) { picked.delete(id); ctx.rest(); } else { picked.add(id); const [n, a] = ACTS[id]; ctx.act(n, a); }
      draw();
    }));
  }

  return {
    id: "ai",
    kicker: "AI helpers",
    title: () => `Want a hand with <mark>writing and files</mark>?`,
    sub: () => `Optional. The AI runs <b>on this PC</b>: what you write and your files aren't sent anywhere. Pick none and nothing is downloaded.`,
    body: () => `${grid()}
      <p class="small" id="aiCost" aria-live="polite">${cost()}</p>
      <p class="small">Have your own model (Ollama, LM Studio or a cloud API key)? Settings → AI.</p>`,
    bind: (root: HTMLElement) => { el = root; wire(); draw(); },
    enter: () => ctx.act("think"),
    next: () => (picked.size ? "Continue" : "Not now"),
    summary: () => {
      const t = aiSummary(picked, dl);
      return t ? [{ icon: "sparkles", text: t }] : [];
    },
    save: async () => {
      const patch = applyAi(picked, from);
      if (Object.keys(patch).length) setAi(patch);
    },
  };
}
