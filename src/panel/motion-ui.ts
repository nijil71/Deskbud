// DOM wiring for the time bar, the odometer and dust delete. Pure logic lives in shared/motion.ts.
import {
  canFilter, catApps, daySlices, odoDigits, type CatId,
} from "../shared/motion";
import { fmtDur, type DayLog } from "../services/activity";

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

// ------------------------------------------------------------------ time bar

/** The day's time by category over its app list. Hovering lights a category up; clicking it lists only
 *  its apps, in the same space, so nothing below moves. `rowsHtml` draws the app rows of a day. */
export function mountTimeBar(host: HTMLElement, day: DayLog, rowsHtml: (d: DayLog) => string) {
  let d = day, ids = "";
  let hover: CatId | null = null, pick: CatId | null = null;
  const light = () => {
    const on = hover ?? pick;
    host.querySelectorAll<HTMLElement>(".rt [data-cat]").forEach((el) => {
      el.classList.toggle("on", on === el.dataset.cat);
      el.classList.toggle("dim", !!on && on !== el.dataset.cat);
      if (el.matches("button")) el.setAttribute("aria-pressed", String(pick === el.dataset.cat));
    });
  };
  const list = () => {
    const box = host.querySelector<HTMLElement>(".rt-list")!;
    box.toggleAttribute("data-cat", !!pick);
    if (pick) box.dataset.cat = pick;
    box.innerHTML = rowsHtml(pick ? { ...d, apps: catApps(d.appCats ?? {}, pick), things: {} } : d);
  };
  const choose = (id: CatId) => {
    const box = host.querySelector<HTMLElement>(".rt-list")!;
    if (!pick) box.style.minHeight = `${box.offsetHeight}px`; // a shorter list keeps the room of the full one
    pick = pick === id ? null : id;
    if (!pick) box.style.minHeight = "";
    list(); light();
  };
  const draw = () => {
    const slices = daySlices(d.cats), can = canFilter(d.cats, d.appCats);
    const now = `${can}:${slices.map((s) => s.id).join()}`;
    if (!can || !slices.some((s) => s.id === pick)) pick = null;
    if (now === ids) {
      for (const s of slices) {
        host.querySelector<HTMLElement>(`.rt-seg[data-cat="${s.id}"]`)!.style.flexGrow = String(Math.round(s.sec));
        host.querySelector(`.rt-leg[data-cat="${s.id}"] b`)!.textContent = fmtDur(s.sec);
      }
      list(); light();
      return;
    }
    ids = now;
    const tag = can ? "button" : "span";
    host.innerHTML = `${slices.length ? `<div class="rt${can ? " can" : ""}">
      <div class="rt-segs" aria-hidden="true">${slices.map((s) => `<i class="rt-seg" data-cat="${s.id}" style="flex-grow:${Math.round(s.sec)}"></i>`).join("")}</div>
      <div class="rt-legend" role="group" aria-label="Time by category">${slices.map((s) =>
        `<${tag} class="rt-leg" data-cat="${s.id}"${can ? ` type="button" title="Show only these apps"` : ""}><i></i>${esc(s.name)} <b>${esc(fmtDur(s.sec))}</b></${tag}>`).join("")}</div>
    </div>` : ""}<div class="rt-list"></div>`;
    host.querySelectorAll<HTMLElement>(".rt [data-cat]").forEach((el) => {
      const id = el.dataset.cat as CatId;
      el.onpointerenter = () => { hover = id; light(); };
      if (can) el.onclick = () => choose(id);
    });
    const bar = host.querySelector<HTMLElement>(".rt");
    if (bar) bar.onpointerleave = () => { hover = null; light(); };
    list(); light();
  };
  draw();
  return { update(next: DayLog) { d = next; draw(); } };
}

// ------------------------------------------------------------------ odometer

/** What you see is drawn from CSS, so copying or a screen reader gets the number itself, once. */
export function odoHtml(text: string): string {
  const inner = odoDigits(text).map(({ ch, digit }) =>
    digit ? `<span class="odo-d"><span class="odo-reel" style="transform:translateY(${-Number(ch) * 1.2}em)"></span></span>`
      : `<span class="odo-u" data-ch="${ch === " " ? "\u00a0" : esc(ch)}"></span>`,
  ).join("");
  return `<span class="odo" data-odo="${esc(text)}"><span class="sr-only">${esc(text)}</span><span class="odo-v" aria-hidden="true">${inner}</span></span>`;
}

/** Statistics update immediately, preserving their accessible text. */
export function setOdo(host: HTMLElement, text: string): void {
  if (host.querySelector<HTMLElement>(".odo")?.dataset.odo === text) return;
  host.innerHTML = odoHtml(text);
}
/** Callers retain their existing Undo. There is no decorative delay before deletion. */
export function dustAway(element: HTMLElement): Promise<void> { element.remove(); return Promise.resolve(); }
