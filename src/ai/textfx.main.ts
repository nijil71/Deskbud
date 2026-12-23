// Text actions, the buddy's side (loaded by main.ts from src/ai/*.main.ts).
//  • He does the work: while the text model loads he has a coffee ("waking"), while it writes he
//    sits and writes with a pencil, and when a fix lands he pushes his glasses up.
//  • Right-click → Writing help: what the model is doing, its hotkeys, auto-fix on/off, and which
//    model to use (Auto picks the biggest that fits in free RAM).
import { keysOf } from "../shared/hotkeys";
import { emit, listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { icon } from "../shared/icons";
import { dateKey } from "../buddy/diary";
import { aiHas } from "./aicfg";

interface Ctx {
  buddy: { play: (name: string, args?: unknown, opts?: { force?: boolean }) => Promise<boolean>; stop: () => void; actionName: string; hidden: boolean };
  ui: { say: (html: string, o?: Record<string, unknown>) => unknown; refreshMenu: () => void; currentKey: string; bubbleVisible: boolean };
  voice: { inCall: boolean; mode: string };
  PRIO: { high: number; normal: number; you: number };
  menu: (f: () => { label: string; icon: string; fn: () => void; tip?: string } | null) => void;
}

/** A rewrite pasted over your text (Replace or Ctrl+Alt+F), kept in memory by textfx.rs (last 10). */
interface Rewrite { at: number; app: string; how: string; before: string; after: string }
interface Status { state: "missing" | "asleep" | "waking" | "ready"; model: string; models: { label: string; mb: number }[]; autofix: boolean; history?: Rewrite[]; kept?: string[];
  /** pre-warm (prewarm.rs): its switch and counter */
  prewarm?: { on: boolean; warmed: number; used: number; unused: number; cold: number } }

/** The day's writing help, for the line in My day (src/ai/writing.panel.ts reads it): messages
 *  tidied (a rewrite or fix pasted in) and typos fixed (auto-fix, and the words a Fix changed).
 *  On this PC only, 60 days. */
export const DAYS_KEY = "fx-days";
export type WritingDays = Record<string, { tidied: number; typos: number }>;

const APP_NAMES: Record<string, string> = {
  "ms-teams.exe": "Teams", "teams.exe": "Teams", "olk.exe": "Outlook", "outlook.exe": "Outlook", "code.exe": "VS Code", "cursor.exe": "Cursor",
  "msedge.exe": "Edge", "chrome.exe": "Chrome", "firefox.exe": "Firefox", "slack.exe": "Slack", "winword.exe": "Word", "notepad.exe": "Notepad",
};
const appName = (exe: string) => APP_NAMES[exe] ?? (exe ? exe.replace(/\.exe$/i, "").replace(/^./, (c) => c.toUpperCase()) : "");
const ago = (at: number) => {
  const m = Math.round((Date.now() - at) / 60_000);
  return m < 1 ? "just now" : m < 60 ? `${m} min ago` : `${Math.round(m / 60)} h ago`;
};

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

const CSS = `
.wh { min-width: 236px; gap: 6px; }
.wh-st { display: flex; align-items: center; gap: 6px; font-weight: 600; }
.wh-dot { width: 8px; height: 8px; border-radius: 50%; background: rgba(127,127,127,.5); flex: none; }
.wh-dot.ready { background: #3fb950; } .wh-dot.waking { background: #d29922; animation: wh-pulse 1s ease-in-out infinite alternate; }
@keyframes wh-pulse { to { opacity: .35; } }
.wh-st small { font-weight: 500; opacity: .65; }
.wh-keys { display: grid; grid-template-columns: auto 1fr; gap: 3px 8px; align-items: baseline; font-size: var(--fs-1); }
.wh-keys kbd { font: inherit; font-weight: 700; padding: 0 5px; border-radius: 4px; border: 1px solid var(--ui-line); white-space: nowrap; }
.wh-row { display: flex; align-items: center; gap: 8px; cursor: pointer; padding: 3px 0; }
.wh-row span { flex: 1; } .wh-row em { display: block; font-style: normal; font-size: var(--fs-1); opacity: .65; }
.wh-sw { width: 28px; height: 16px; border-radius: 8px; background: rgba(127,127,127,.35); position: relative; flex: none; transition: background .15s; }
.wh-sw::after { content: ""; position: absolute; top: 2px; left: 2px; width: 12px; height: 12px; border-radius: 50%; background: #fff; transition: transform .15s; }
.wh-sw.on { background: #3fb950; } .wh-sw.on::after { transform: translateX(12px); }
.wh-seg { display: flex; gap: 3px; } .wh-seg button { flex: 1; font: inherit; font-size: var(--fs-1); padding: 3px 4px; border-radius: 6px; border: 1px solid var(--ui-line); background: transparent; color: inherit; cursor: pointer; }
.wh-seg button.on { background: rgba(127,127,127,.22); font-weight: 700; }
.wh-hist { display: flex; flex-direction: column; gap: 2px; max-height: 168px; overflow-y: auto; margin: 0 -4px; }
.wh-h { display: flex; align-items: center; gap: 8px; padding: 3px 4px; border-radius: 6px; }
.wh-h:hover { background: rgba(127,127,127,.12); }
.wh-h span { flex: 1; min-width: 0; font-size: var(--fs-1); }
.wh-h b { font-weight: 600; } .wh-h small { opacity: .6; }
.wh-h q { display: block; quotes: none; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; opacity: .75; }
.wh-h button { flex: none; font: inherit; font-size: var(--fs-1); padding: 2px 7px; border-radius: 6px; border: 1px solid var(--ui-line); background: transparent; color: inherit; cursor: pointer; }
.wh-h button.done { border-color: #3fb950; color: #3fb950; }
.wh-kept { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; margin: -2px 0 2px 26px; font-size: var(--fs-1); }
.wh-kept em { font-style: normal; opacity: .65; margin-right: 2px; }
.wh-kept button { font: inherit; padding: 1px 4px 1px 7px; border-radius: 6px; border: 1px solid var(--ui-line); background: transparent; color: inherit; cursor: pointer; }
.wh-kept button b { font-weight: 400; opacity: .55; margin-left: 3px; }
.wh-kept button:hover b { opacity: 1; }
`;

/** An error message or stack trace (what a log line, a compiler or a runtime prints when it fails). */
const ERROR = /\b[A-Z]\w*(Error|Exception)\b|Traceback \(most recent call last\)|panicked at |error\[E\d{4}\]|npm ERR!|^\s*at \S+ \(?\S+:\d+:\d+\)?$|^(fatal|error): |Segmentation fault|Unhandled (promise )?rejection|ENOENT|EACCES|ECONNREFUSED|exit code [1-9]\d*/m;

/** "explain" for an error, "summary" for a long piece of prose (a message, an email, an article),
 *  "" for anything else (a link, code, a name, a short line). */
export function offerFor(t: string): "explain" | "summary" | "" {
  if (t.length < 25 || t.length > 6000) return "";
  if (ERROR.test(t)) return "explain";
  const words = t.split(/\s+/).length;
  const sentences = (t.match(/[.!?](\s|$)/g) ?? []).length;
  const letters = (t.match(/[\p{L}\s,.'’!?-]/gu) ?? []).length / t.length;
  const codey = /[{};=<>]|=>|\(\)|^\s*(import|const|let|def|function|class|SELECT|#include)\b/m.test(t);
  return words >= 120 && sentences >= 5 && letters > 0.93 && !codey ? "summary" : "";
}

export function init(ctx: object) {
  const c = ctx as Ctx;
  const style = document.createElement("style");
  style.textContent = CSS;
  document.head.append(style);

  let st: Status | null = null;
  let panel: HTMLElement | null = null;

  void listen<string>("fx:say", (e) => void c.ui.say(e.payload, { ms: 4500, prio: c.PRIO.high, key: "textfx" }));
  void listen<string>("af:say", (e) => void c.ui.say(e.payload, { ms: 3500, prio: c.PRIO.normal, key: "autofix" }));
  void listen<Status>("fx:status", (e) => {
    st = e.payload;
    if (panel?.isConnected) render(panel); else panel = null;
    c.ui.refreshMenu();
  });
  void emit("fx:status-ask");

  // ---- he does the work
  let mood = "idle";
  const ours = () => ["doodle", "coffee"].includes(c.buddy.actionName);
  const quiet = () => c.voice.inCall || c.buddy.hidden;
  async function act(m: string) {
    const was = mood;
    mood = m;
    if (quiet()) return;
    if (m === "waking" && was !== "waking") {
      // the coffee runs ~7 s; if the model's still loading after it, he starts writing
      void c.buddy.play("coffee", { text: "Waking up my writing brain… ☕", busy: true }, { force: true }).then(() => {
        if ((mood === "waking" || mood === "writing") && c.buddy.actionName !== "doodle") void c.buddy.play("doodle", { dur: 300, quiet: true }, { force: true });
      });
    } else if (m === "writing" && c.buddy.actionName !== "doodle") {
      // the model's ready: the cup goes down and he starts writing
      void c.buddy.play("doodle", { dur: 300, quiet: true }, { force: true });
    } else if (m === "fixed" || m === "done") {
      if (ours()) c.buddy.stop();
      void c.buddy.play("fixGlasses", undefined, { force: true });
      if (m === "fixed") c.ui.say("Fixed ✓", { ms: 1600, key: "textfx" });
    } else if (m === "idle" && ours()) {
      c.buddy.stop();
    }
  }
  void listen<string>("fx:mood", (e) => void act(e.payload));

  // ---- the day's counts, for My day
  void listen<{ tidied: number; typos: number }>("fx:count", (e) => {
    let days: WritingDays = {};
    try { days = JSON.parse(localStorage.getItem(DAYS_KEY) ?? "{}") as WritingDays; } catch { /* start again */ }
    const d = (days[dateKey(Date.now())] ??= { tidied: 0, typos: 0 });
    d.tidied += e.payload.tidied;
    d.typos = Math.max(0, d.typos + e.payload.typos);
    for (const k of Object.keys(days).sort().slice(0, -60)) delete days[k];
    localStorage.setItem(DAYS_KEY, JSON.stringify(days));
  });
  void listen("fx:used", () => {}); // the old "magic" flourish: replaced by the writing above

  // ---- you copied an error or a long message: offer to explain or summarise it
  // "Not now" twice for a kind stops that offer (like the video download offer).
  const nope: Record<string, number> = JSON.parse(localStorage.getItem("fx-nope") ?? "{}");
  let offered = "";
  void listen<string>("clipboard", (e) => {
    const t = e.payload.trim();
    const act = offerFor(t);
    if (!act || !st || st.state === "missing" || (nope[act] ?? 0) >= 2 || t === offered) return;
    if (c.voice.mode === "quiet" || c.voice.inCall || c.buddy.hidden || c.ui.bubbleVisible) return;
    offered = t;
    const err = act === "explain";
    c.ui.say(err ? "Copied an error. Want me to explain it?" : "That's a long one. Want the short version?", {
      key: "fx-offer", ms: 9000, prio: c.PRIO.normal,
      buttons: [
        { label: err ? "Explain" : "Summarise", primary: true, fn: () => void emit("fx:open-text", { text: t, act }) },
        { label: "Not now", fn: () => { nope[act] = (nope[act] ?? 0) + 1; localStorage.setItem("fx-nope", JSON.stringify(nope)); } },
      ],
    });
  });

  // ---- a web page with a lot to read (pagesum.rs, once a page): offer a summary of it
  // "Not now" three times in a row stops the offer; a summary taken starts the count again.
  void listen<{ hwnd: number; title: string }>("fx:page-offer", (e) => {
    if (!st || st.state === "missing" || (nope.page ?? 0) >= 3) return;
    if (c.voice.mode === "quiet" || c.voice.inCall || c.buddy.hidden || c.ui.bubbleVisible) return;
    c.ui.say("Lots to read here. Want a summary of this page?", {
      key: "fx-page", ms: 8000, prio: c.PRIO.normal,
      buttons: [
        { label: "Summarise", primary: true, fn: () => { nope.page = 0; localStorage.setItem("fx-nope", JSON.stringify(nope)); void emit("fx:summarize-page", { hwnd: e.payload.hwnd }); } },
        { label: "Not now", fn: () => { nope.page = (nope.page ?? 0) + 1; localStorage.setItem("fx-nope", JSON.stringify(nope)); } },
      ],
    });
  });

  // ---- right-click → Writing help
  c.menu(() => {
    if (!st || st.state === "missing" || !(aiHas("writing") || aiHas("fix_in_place") || aiHas("autofix"))) return null;
    const hint = st.state === "ready" ? `ready · ${st.model}` : st.state === "waking" ? "waking up…" : "asleep";
    return { label: "Writing help…", icon: "pencil", fn: show, tip: `Text model ${hint}. Rewrite, fix and auto-fix` };
  });

  function show() {
    void emit("fx:status-ask");
    c.ui.say(`<div class="shelf wh"></div>`, {
      html: true, ms: 60_000, key: "!writing", prio: c.PRIO.you, once: true,
      onShow: (el: HTMLElement) => { panel = el.querySelector(".wh"); if (panel) render(panel); },
      buttons: [{ label: "Done", fn: () => { panel = null; } }],
    });
  }

  function render(el: HTMLElement) {
    const s = st;
    if (!s) return;
    const line = s.state === "ready" ? `Ready <small>· ${esc(s.model)} model loaded</small>`
      : s.state === "waking" ? `Waking up <small>· loading ${esc(s.model)}</small>`
      : `Asleep <small>· wakes when you use it</small>`;
    // words you undid twice: auto-fix leaves them alone; × fixes them again
    const kept = s.kept?.length ? `<div class="wh-kept"><em>Leaves alone:</em>${s.kept.map((w) => `<button data-k="${esc(w)}" title="Fix &quot;${esc(w)}&quot; again">${esc(w)}<b>×</b></button>`).join("")}</div>` : "";
    // pre-warm: its switch, and once it has numbers, whether it earns its RAM
    const pw = s.prewarm;
    const pwNums = pw && (pw.warmed || pw.cold) ? `<div class="wh-kept"><em>Warmed ${pw.warmed} · used ${pw.used} · unused ${pw.unused} · cold starts ${pw.cold}</em></div>` : "";
    const warmRow = pw ? `<div class="wh-row" data-pw>${icon("zap", "i ie")}<span>Warm up while I type<em>Loads the model as you write a long message in an app you've used this in. Only plugged in, not in a call, with RAM to spare</em></span><i class="wh-sw ${pw.on ? "on" : ""}"></i></div>${pwNums}` : "";
    // Recent rewrites (newest first, in memory only): each with the text it replaced
    const rewrites = s.history ?? [];
    const hist = rewrites.length ? `<small>Recent rewrites</small><div class="wh-hist">${rewrites.map((r, i) => {
      const where = [appName(r.app), ago(r.at)].filter(Boolean).join(" · ");
      const orig = r.before.replace(/\s+/g, " ").trim();
      return `<div class="wh-h"><span><b>${esc(r.how)}</b> <small>· ${esc(where)}</small><q title="${esc(orig.slice(0, 500))}">${esc(orig.slice(0, 120))}</q></span><button data-h="${i}" title="Copy the text before this rewrite">Original</button></div>`;
    }).join("")}</div>` : "";
    el.innerHTML = `<small>Writing help</small>
      <div class="wh-st"><span class="wh-dot ${s.state}"></span><span>${line}</span></div>
      <div class="wh-keys">
        <kbd>Ctrl Alt R</kbd><span>Rewrite, polish, explain what you selected</span>
        <kbd>Ctrl Alt F</kbd><span>Fix the spelling where you're typing</span>
      </div>
      <div class="wh-row" data-af>${icon("check", "i ie")}<span>Auto-fix typos<em>In your browser, as you type. ${keysOf("autofix")}</em></span><i class="wh-sw ${s.autofix ? "on" : ""}"></i></div>
      ${kept}${warmRow}${hist}
      <div class="wh-row" data-ai>${icon("gear", "i ie")}<span>AI settings<em>Which helpers are on, your own model, downloads</em></span></div>`;
    el.querySelector<HTMLElement>("[data-ai]")?.addEventListener("click", () => void invoke("open_panel", { tab: "settings:ai" }).catch(() => {}));
    el.querySelectorAll<HTMLElement>("[data-af], [data-h], [data-k], [data-pw], [data-ai]").forEach((b) => b.addEventListener("pointerdown", (e) => e.stopPropagation()));
    el.querySelector<HTMLElement>("[data-pw]")?.addEventListener("click", () => void emit("fx:prewarm-set", { on: !s.prewarm?.on }));
    // fix that word again
    el.querySelectorAll<HTMLButtonElement>("[data-k]").forEach((b) => b.addEventListener("click", () => void emit("af:forget", { word: b.dataset.k })));
    // the original back: onto your clipboard (and into clipboard history), to paste where it was
    el.querySelectorAll<HTMLButtonElement>("[data-h]").forEach((b) => b.addEventListener("click", () => {
      const r = rewrites[Number(b.dataset.h)];
      if (!r) return;
      void emit("fx:copy", { text: r.before });
      b.textContent = "Copied"; b.classList.add("done");
    }));
    el.querySelector<HTMLElement>("[data-af]")?.addEventListener("click", () => void emit("af:set", { on: !s.autofix }));
  }
}
