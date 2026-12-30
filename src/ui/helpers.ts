// Little helpers: one small clay figure beside the buddy for each Claude Code session he isn't acting
// out himself. A helper shows what its session is doing (a tiny icon above its head), jumps with a
// "!" when that session needs you, cheers when it finishes, and takes you to its window on a click.
// Four spots at his feet (two each side); a fifth session or more turns the last spot into "+N".
import type { Overlay } from "./overlay";
import type { HelperView, Act } from "../services/claude";
import { ACT_WORDS } from "../services/claude";
import { icon } from "../shared/icons";

/** Left edge of each spot in the buddy's box (280 px wide, feet on y 356): nearest first. */
const SPOTS = [211, 39, 247, 3];

const ICON: Record<Act, string> = {
  think: "dots", read: "book", search: "search", edit: "pencil", plan: "clipboard", web: "globe", agent: "wand",
  test: "flask", build: "hammer", install: "box", git: "branch", run: "terminal", tool: "wrench",
};

/** A small clay block with arms and four legs: Claude's, not another of him. One outline, drawn as a white
 *  edge (for dark wallpapers), the ink line, then the clay. */
const BLOCK = "M5 12H25V17H28.5V22H25V28.5H24V35H21.4V28.5H19.6V35H17V28.5H13V35H10.4V28.5H8.6V35H6V28.5H5V22H1.5V17H5Z";
const BODY = `<svg class="hb" viewBox="0 0 30 38" aria-hidden="true">
  <path class="hb-edge" d="${BLOCK}"/><path class="hb-line" d="${BLOCK}"/><path class="hb-clay" d="${BLOCK}"/>
  <path class="hb-eye" d="M9.4 16h2.6v5h-2.6z M18 16h2.6v5H18z"/>
</svg>`;

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

export class Helpers {
  private spots: HTMLDivElement[] = [];
  private shown: (HelperView | null)[] = [];
  private go: (h: HelperView) => void = () => {};
  /** false hides them all (switched off, or he's being dragged / in the air) */
  visible = () => true;

  constructor(host: HTMLElement, ui: Overlay) {
    for (const x of SPOTS) {
      const el = document.createElement("div");
      el.className = "helper";
      el.style.left = `${x}px`;
      el.setAttribute("role", "button");
      el.innerHTML = `<span class="h-tag"></span><span class="h-ic"></span>${BODY}`;
      const i = this.spots.length;
      el.addEventListener("click", (e) => {
        e.stopPropagation();
        const h = this.shown[i];
        if (h) this.go(h);
      });
      host.appendChild(el);
      ui.hitExtras.push(el);
      this.spots.push(el);
      this.shown.push(null);
    }
  }

  /** Redraw from the watcher's list (claude.ts helpers()). Spots keep their session while it lasts,
   *  so a helper doesn't jump to the other side when another one comes or goes. */
  update(list: HelperView[], go: (h: HelperView) => void) {
    this.go = go;
    const on = this.visible();
    const n = this.spots.length;
    const want = on ? list : [];
    // keep each session in the spot it already has; new ones take the nearest free spot
    const next: (HelperView | null)[] = this.shown.map((h) => (h ? want.find((x) => x.key === h.key) ?? null : null));
    for (const h of want) {
      if (next.some((x) => x?.key === h.key)) continue;
      const free = next.indexOf(null);
      if (free >= 0) next[free] = h;
    }
    // more sessions than spots: the farthest spot says how many more
    const extra = want.length - next.filter(Boolean).length;
    this.spots.forEach((el, i) => {
      const h = next[i];
      if (extra > 0 && i === n - 1) {
        this.shown[i] = null;
        this.paint(el, null, extra + (h ? 1 : 0));
        return;
      }
      this.shown[i] = h;
      this.paint(el, h, 0);
    });
  }

  private paint(el: HTMLDivElement, h: HelperView | null, more: number) {
    if (!h && !more) { el.classList.remove("show"); return; }
    const state = h ? h.state : "more";
    const glyph = !h ? "" : h.state === "waiting" ? "alert" : h.state === "done" ? "check" : ICON[h.act];
    const sig = `${state}|${glyph}|${h?.project ?? more}`;
    if (el.dataset.sig !== sig) {
      el.dataset.sig = sig;
      el.dataset.state = state;
      el.querySelector(".h-ic")!.innerHTML = h ? icon(glyph) : `+${more}`;
      const name = h?.project || "Claude";
      el.querySelector(".h-tag")!.innerHTML = h ? esc(name.length > 14 ? name.slice(0, 13) + "…" : name) : "";
      const what = !h ? `${more} more Claude sessions: right-click me to see them all`
        : h.state === "waiting" ? `${name}: Claude needs you. Click to go there`
        : h.state === "done" ? `${name}: Claude finished. Click to go there`
        : `${name}: Claude is ${ACT_WORDS[h.act]}. Click to go there`;
      el.title = what;
      el.setAttribute("aria-label", what);
      // the new icon pops in
      const ic = el.querySelector<HTMLElement>(".h-ic")!;
      ic.classList.remove("pop"); void ic.offsetWidth; ic.classList.add("pop");
    }
    el.classList.add("show");
  }
}
