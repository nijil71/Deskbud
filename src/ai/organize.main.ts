// Organise, the buddy's side (loaded by main.ts from src/ai/*.main.ts).
//  • Right-click him → Organise this folder… tidies the folder open in File Explorer.
//  • Or right-click any folder in Explorer → Organise with Deskbud (organize.rs registers it).
//  • It runs on its own: he thinks while it works, with a small progress bubble (Stop), then holds up
//    a box and says what he did, with Undo, What moved and Open folder.
import { emit, listen } from "@tauri-apps/api/event";

type Button = { label: string; fn: () => void; primary?: boolean };
interface Ctx {
  buddy: { play: (name: string, args?: unknown, opts?: { force?: boolean }) => Promise<boolean>; hidden: boolean };
  ui: {
    say: (html: string, o?: { html?: boolean; ms?: number; prio?: number; key?: string; buttons?: Button[]; once?: boolean }) => unknown;
    bubble: HTMLElement; bubbleVisible: boolean; currentKey: string | null;
  };
  PRIO: { high: number; normal: number; you: number };
  menu: (f: () => { label: string; icon: string; fn: () => void; tip?: string } | null) => void;
}

const KEY = "!organize";
const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
const esc = (s: string) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

interface Progress { id: number; looked: number; total: number; moved: number; current: string; note: string }
interface Finished { id: number; name: string; dir: string; moved: number; renamed: number; folders: number; left: number; skipped_unsure: number; failed: number; stopped: boolean; note: string }

export function init(c: Ctx) {
  let name = "";
  /** a tidy is running; the last one's report can still be opened (also for Undo) */
  let running = false, last = "";
  // closed the bubble? the menu is the way back to it
  c.menu(() => running
    ? { label: `Tidying ${name}… show progress`, icon: "folder", tip: "Where it's up to, with Stop", fn: () => emit("org:report-open") }
    : { label: "Organise this folder…", icon: "folder", tip: "Tidy the folder open in File Explorer. Or right-click any folder → Organise with Deskbud.", fn: () => emit("org:open", {}) });
  c.menu(() => !running && last ? { label: `What I tidied in ${last}`, icon: "check", tip: "Where every file went, and Undo", fn: () => emit("org:report-open") } : null);
  const say = (text: string) => c.ui.say(text, { ms: 5000, prio: c.PRIO.high, key: "organize" });

  const line = (p: { looked: number; total: number; moved: number }) => `<span class="org-n">${p.looked} of ${p.total} looked at${p.moved ? `, ${p.moved} moved` : ""}</span>`;
  const showProgress = (p: { looked: number; total: number; moved: number }) =>
    c.ui.say(`Tidying <b>${esc(name)}</b>…<br><small>${line(p)}</small>`, {
      html: true, ms: 15 * 60_000, prio: c.PRIO.you, key: KEY,
      buttons: [{ label: "Stop", fn: () => emit("org:stop") }, { label: "Watch", fn: () => emit("org:report-open") }],
    });

  listen<string>("org:say", (e) => say(e.payload));
  listen<{ id: number; name: string; total: number }>("org:start", (e) => {
    name = e.payload.name;
    running = true;
    if (!c.buddy.hidden) void c.buddy.play("think", {});
    showProgress({ looked: 0, total: e.payload.total, moved: 0 });
  });
  listen<Progress>("org:progress", (e) => {
    // in place: saying it again would replay the pop-in for every file
    if (c.ui.bubbleVisible && c.ui.currentKey === KEY) {
      const n = c.ui.bubble.querySelector<HTMLElement>(".org-n");
      if (n) n.outerHTML = line(e.payload);
    }
  });
  listen<Finished>("org:done", (e) => {
    const d = e.payload;
    running = false;
    last = d.name;
    const did = [
      d.moved && `moved ${plural(d.moved, "file")} into ${plural(d.folders, "folder")}`,
      d.renamed && `renamed ${d.renamed}`,
    ].filter(Boolean).join(" and ");
    const rest = [
      d.left - d.skipped_unsure > 0 && `left ${d.left - d.skipped_unsure} I wasn't sure about`,
      d.skipped_unsure && `skipped ${d.skipped_unsure} I wasn't sure about last time`,
      d.failed && `${d.failed} wouldn't budge`,
    ].filter(Boolean).join("; ");
    const head = d.stopped ? `Stopped tidying <b>${esc(d.name)}</b>` : `Tidied <b>${esc(d.name)}</b>`;
    const text = did ? `${head}: ${did}.${rest ? `<br><small>${rest[0].toUpperCase()}${rest.slice(1)}.</small>` : ""}` : `${head}. Nothing needed moving.${rest ? `<br><small>${rest[0].toUpperCase()}${rest.slice(1)}.</small>` : ""}`;
    const buttons: Button[] = [];
    if (did) buttons.push({ label: "Undo", fn: () => emit("org:undo", { id: d.id }) });
    if (d.skipped_unsure) buttons.push({ label: "Look again", fn: () => emit("org:again") });
    buttons.push({ label: "What moved", fn: () => emit("org:report-open"), primary: true });
    if (did) buttons.push({ label: "Open folder", fn: () => emit("org:show", { path: d.dir }) });
    c.ui.say(text, { html: true, ms: 20_000, prio: c.PRIO.you, key: KEY, buttons });
    if (did && !c.buddy.hidden) void c.buddy.play("holdUp", { prop: "box", dur: 3 }, { force: true });
  });
  listen<{ restored: number; failed: number }>("org:undone", (e) => {
    const { restored, failed } = e.payload;
    c.ui.say(`Put ${plural(restored, "file")} back where they were, under their old names.${failed ? ` ${failed} I couldn't.` : ""}`, { ms: 5000, prio: c.PRIO.you, key: KEY });
  });
}
