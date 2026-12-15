// The on-device models at the desk, the buddy's side (src-tauri/src/ai/deskai.rs).
//  • Right-click → Find anything…: describe a file ("the photo of the whiteboard", "my electricity
//    bill") and he digs through the content index (index.rs), catches the best match and lists the
//    rest, each with Open and Show in folder.
//  • "What's in it?" on the files he grabs (you copied them) or catches (a download or screenshot):
//    he reads it and says in a sentence what it is.
import { emit, listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { fileActs } from "../ui/deskwatch";
import { icon } from "../shared/icons";
import { aiHas } from "./aicfg";

interface Ctx {
  buddy: { play: (name: string, args?: unknown, opts?: { force?: boolean }) => Promise<boolean>; stop: () => void; actionName: string; hidden: boolean };
  ui: { say: (html: string, o?: Record<string, unknown>) => unknown; hideBubble?: () => void; currentKey: string; bubbleVisible: boolean };
  menu: (f: () => { label: string; icon: string; fn: () => void; tip?: string } | null) => void;
}
interface Hit { path: string; text: string; score: number; sure: boolean; at: number }

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const base = (p: string) => p.split(/[\\/]/).pop() || p;
const short = (s: string, n: number) => (s.length > n ? s.slice(0, n - 1) + "…" : s);
const PIC = /\.(png|jpe?g|gif|webp|bmp)$/i;
const READABLE = /\.(png|jpe?g|gif|webp|bmp|pdf|docx|pptx|xlsx|txt|md|csv|rtf)$/i;
const ago = (ms: number) => {
  const d = Math.round((Date.now() - ms) / 86_400_000);
  return d < 1 ? "today" : d === 1 ? "yesterday" : d < 30 ? `${d} days ago` : new Date(ms).toLocaleDateString([], { day: "numeric", month: "short", year: "numeric" });
};

let seq = 0;
function ask<T>(ev: string, done: string, payload: Record<string, unknown>, ms: number): Promise<T> {
  const id = ++seq;
  return new Promise<T>((res, rej) => {
    let off: (() => void) | null = null;
    const t = setTimeout(() => { off?.(); rej(new Error("that took too long")); }, ms);
    void listen<{ id: number; error?: string } & T>(done, (e) => {
      if (e.payload.id !== id) return;
      clearTimeout(t); off?.();
      if (e.payload.error) rej(new Error(e.payload.error)); else res(e.payload);
    }).then((u) => { off = u; void emit(ev, { id, ...payload }); });
  });
}

export function init(c: Ctx) {
  const { buddy: b, ui } = c;
  const css = document.createElement("style");
  // his bubble is 228 px wide by default: these two need room for a text field and file names
  css.textContent = `.bubble:has(.ix-f) { max-width: 300px; } .bubble:has(.ix-list) { max-width: 340px; }
    .ix-f { display: flex; flex-direction: column; gap: 5px; width: 268px; }
    .ix-f small { font-weight: 500; opacity: .7; }
    .ix-row { display: flex; gap: 6px; align-items: center; }
    .ix-q { flex: 1 1 auto; width: 0; min-width: 0; box-sizing: border-box; font: inherit; padding: 4px 8px; border-radius: 8px; border: 1.5px solid var(--ui-line); background: transparent; color: inherit; }
    .ix-row .btn { flex: none; }
    .ix-list { width: 308px; }
    .ix-list .ix-hit { cursor: pointer; align-items: flex-start; padding: 5px 6px; }
    .ix-list .ix-hit > span { white-space: normal; }
    .ix-hit b { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .ix-hit em { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; font-style: normal; font-weight: 400; opacity: .7; font-size: .9em; line-height: 1.3; }
    .ix-hit .ix-dir { flex: none; display: grid; place-items: center; width: 28px; height: 28px; padding: 0; border-radius: 8px; border: 1.5px solid var(--ui-line); background: transparent; color: inherit; cursor: pointer; }
    .ix-hit .ix-dir:hover { background: rgba(127,127,127,.15); }
    .ix-hit .ix-dir svg { width: 16px; height: 16px; }`;
  document.head.appendChild(css);

  // ------------------------------------------------------------ "What's in it?"
  async function about(path: string) {
    void b.play("holdUp", { prop: PIC.test(path) ? "pic" : "paper", read: true, dur: 30 }, { force: true });
    ui.say(`Reading <b>${esc(short(base(path), 30))}</b>… 👀`, { html: true, ms: 60_000, key: "ix-about", prio: 9 });
    try {
      const r = await ask<{ text: string }>("ix:about", "ix:about-done", { path }, 240_000);
      b.stop();
      void b.play("holdUp", { prop: PIC.test(path) ? "pic" : "paper", dur: 3 }, { force: true });
      ui.say(`<b>${esc(short(base(path), 34))}</b><br>${esc(r.text)}`, { html: true, ms: 14_000, key: "ix-about",
        buttons: [{ label: "Open", fn: () => void invoke("shell_open", { target: path }) }, { label: "Show in folder", fn: () => void invoke("reveal_file", { path }) }] });
    } catch (e) {
      b.stop();
      ui.say(`Couldn't read it: ${esc((e as Error).message)} 😕`, { ms: 5000, key: "ix-about" });
    }
  }
  fileActs.push((paths) => (aiHas("find") && paths.length === 1 && READABLE.test(paths[0]) ? { label: "What's in it?", fn: () => void about(paths[0]) } : null));

  // ------------------------------------------------------------ Find anything…
  let wasFocused = false;
  function findBox() {
    ui.say(`<form class="ix-f"><b>Find anything</b><small>Describe it: what's in the picture, or what the document is about</small><div class="ix-row"><input class="ix-q" type="search" placeholder="the photo of the whiteboard…" aria-label="What to find" autocomplete="off"><button type="submit" class="btn">Find</button></div></form>`, {
      html: true, ms: 60_000, key: "ix-find", prio: 9,
      onShow: (el: HTMLElement) => {
        const f = el.querySelector<HTMLFormElement>(".ix-f"), q = el.querySelector<HTMLInputElement>(".ix-q");
        if (!f || !q) return;
        void invoke<boolean>("menu_focus", { take: true }).then((ok) => { wasFocused = ok; q.focus(); });
        f.addEventListener("keydown", (k) => { k.stopPropagation(); if (k.key === "Escape") { giveBack(); ui.hideBubble?.(); } });
        f.onsubmit = (s) => { s.preventDefault(); giveBack(); void find(q.value); };
      },
    });
  }
  const giveBack = () => { if (wasFocused) { wasFocused = false; void invoke("menu_focus", { take: false }).catch(() => {}); } };

  async function find(q: string) {
    if (!q.trim()) return;
    void b.play("think", { text: "" }, { force: true });
    ui.say(`Looking for “${esc(short(q.trim(), 40))}”… 🔎`, { html: true, ms: 60_000, key: "ix-find", prio: 9 });
    try {
      const r = await ask<{ hits: Hit[] }>("ix:find", "ix:found", { q }, 90_000);
      b.stop();
      if (!r.hits.length) { ui.say("I couldn't find anything like that 🤷", { ms: 4000, key: "ix-find" }); return; }
      const top = r.hits[0];
      void b.play("catchDrop", { prop: PIC.test(top.path) ? "pic" : "paper" }, { force: true });
      const rows = r.hits.map((h, i) => `<div class="shelf-row ix-hit" data-i="${i}" title="Open ${esc(h.path)}"><span><b>${esc(base(h.path))}</b><em>${esc(ago(h.at))} · ${esc(short(h.text, 140))}</em></span><button class="ix-dir" data-show="${i}" title="Show in folder" aria-label="Show ${esc(base(h.path))} in its folder">${icon("folder")}</button></div>`).join("");
      ui.say(`<div class="shelf ix-list"><small>${top.sure ? "Found it" : "The closest I have"} · click one to open it</small>${rows}</div>`, {
        html: true, ms: 30_000, key: "ix-find", prio: 9, buttons: [{ label: "Done", fn: () => {} }],
        onShow: (el: HTMLElement) => el.querySelectorAll<HTMLElement>(".ix-hit").forEach((row) => row.addEventListener("click", (e) => {
          const h = r.hits[+row.dataset.i!];
          const show = (e.target as HTMLElement).closest("[data-show]");
          void invoke(show ? "reveal_file" : "shell_open", show ? { path: h.path } : { target: h.path });
        })),
      });
    } catch (e) {
      b.stop();
      ui.say(esc((e as Error).message), { ms: 7000, key: "ix-find" });
    }
  }
  if (import.meta.env.DEV) (window as unknown as Record<string, unknown>).__ix = { findBox, find };
  c.menu(() => !aiHas("find") ? null : ({ label: "Find anything…", icon: "search", fn: findBox, tip: "Describe a photo or document and I'll find it (read on this PC)" }));
}
