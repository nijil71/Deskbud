// Him, in his own window: he stands under the list of pages and acts out the one you're on. There is only
// one of him: while he's here he's gone from the taskbar (ui/inwindow.ts), and he goes back there the
// moment the window loses the keyboard, or something needs him: a bubble, his menu, "Hey buddy".
import { emit, listen } from "@tauri-apps/api/event";
import type { Preview } from "./preview";
import type { PoseId } from "../buddy/anims/poses";
import { loadSettings, onSettings, type Settings } from "../shared/settings";

/** what he does on each page */
const DOES: Record<string, PoseId> = {
  focus: "focus", day: "read", notes: "note", clipboard: "files", automations: "thumb", phone: "phone",
  news: "paper", settings: "wrench", help: "ask", launcher: "files",
};
/** his height at scale 1, with a sign or his hair up, and how big he gets */
const TALL = 236, BIGGEST = 0.86, SMALLEST = 0.5;
/** the taskbar one takes him back if it doesn't hear this often enough (the window was closed or froze) */
export const STILL_HERE_MS = 2000;

export interface Him { page: (page: string, section?: string) => void; fit: () => void }

export function mountHim(box: HTMLElement, o: { preview: () => boolean }): Him {
  let him: Preview | null = null, loading = false;
  let page = "", section = "", seen = false, said = false;
  /** the taskbar one lets him come (no bubble up, not hidden by you…) */
  let may = true;
  let S: Settings | null = null;
  const look = () => { if (S) him?.look({ ...S, size: 1 }); };

  /** the room left under the list, as a scale; 0: he doesn't fit, so he stays on the taskbar */
  // (in Settings the wrench he holds up would reach over the page)
  const room = () => {
    if (innerWidth <= 640) return 0;
    const items = document.querySelectorAll<HTMLElement>(page === "settings" ? ".sj" : "#tabs button");
    const last = items[items.length - 1]?.getBoundingClientRect();
    if (!last) return 0;
    const k = Math.min(page === "settings" ? 0.68 : BIGGEST, (innerHeight - last.bottom - 14) / TALL);
    return k < SMALLEST ? 0 : k;
  };
  const awake = () => o.preview() || (document.hasFocus() && !document.hidden);
  /** he's in this window: here, or on the card where he tries things on */
  const tryingOn = () => page === "settings" && section === "looks";

  const fit = () => {
    const k = room(), inside = awake() && page !== "lab" && (tryingOn() || k > 0);
    if (inside !== said) { said = inside; void emit("him-here", inside).catch(() => {}); }
    const on = inside && may && !tryingOn();
    if (on && !him) { load(); return; }
    if (him && k) him.fit(k, 3);
    if (on === seen) return;
    seen = on;
    if (on) { him!.show(true); act(); }
    box.classList.toggle("in", on);
    // (his loop stops once he has faded out)
    if (!on) setTimeout(() => { if (!seen) him?.show(false); }, 200);
  };
  const act = () => { if (seen) him?.act(DOES[page] ?? "wave"); };
  const load = () => {
    if (loading) return;
    loading = true;
    void Promise.all([import("./preview"), loadSettings()]).then(([m, s]) => {
      S = s;
      him = m.mountPreview(box);
      look();
      fit();
    }).catch((e) => console.warn("him:", e));
  };

  onSettings((s) => { S = s; look(); if (seen) act(); });
  let away = 0;
  // a click through to another window and straight back isn't worth a trip
  window.addEventListener("blur", () => { clearTimeout(away); away = window.setTimeout(fit, 250); });
  window.addEventListener("focus", () => { clearTimeout(away); fit(); });
  document.addEventListener("visibilitychange", fit);
  window.addEventListener("resize", fit);
  window.addEventListener("pagehide", () => { void emit("him-here", false).catch(() => {}); });
  setInterval(() => { if (said) void emit("him-here", true).catch(() => {}); }, STILL_HERE_MS);
  void listen<boolean>("him-may", (e) => { may = e.payload; fit(); }).catch(() => {});

  return {
    page: (p, s = "") => {
      const same = p === page;
      page = p; section = s;
      // (the list is drawn and measured first)
      requestAnimationFrame(() => { fit(); if (!same) act(); });
    },
    fit,
  };
}
