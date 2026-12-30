// The welcome's lists: plain lines with a box he ticks in ink. Point at one (or tick it) and he acts
// it out, with a sentence under the list saying what it does. Used by the goals and AI steps.

/** His tick: drawn past the box, like one made with a pen. */
const TICK = `<svg viewBox="0 0 24 24" aria-hidden="true"><path pathLength="1" d="M4.5 13.5 10 19 21 4.5"/></svg>`;
export const box = (round = false) => `<span class="bx${round ? " round" : ""}">${round ? "" : TICK}</span>`;

export interface Pick { id: string; ask: string; on: boolean; note?: string; off?: boolean }

export const pickRow = (p: Pick) =>
  `<button class="goal" data-id="${p.id}" aria-pressed="${p.on}"${p.off ? " disabled" : ""}>${box()}<span>${p.ask}${p.note ? `<em>${p.note}</em>` : ""}</span></button>`;

export const pickList = (label: string, rows: Pick[]) =>
  `<div class="goals" role="group" aria-label="${label}">${rows.map(pickRow).join("")}</div><p class="tell" aria-live="polite"></p>`;

interface Wire<T extends string> {
  tell: (id: T) => string;
  act: (id: T) => void;
  rest: () => void;
  /** switch it; true if it's on now */
  toggle: (id: T) => boolean;
}

/** Wire up a `pickList` inside `root` (again after it's redrawn). */
export function wirePicks<T extends string>(root: HTMLElement, w: Wire<T>) {
  const list = root.querySelector<HTMLElement>(".goals")!, tell = root.querySelector<HTMLElement>(".tell")!;
  let t = 0, last: T | null = null;
  const show = (id: T | null) => {
    if (!list.isConnected) return;
    tell.textContent = id ? w.tell(id) : "";
    if (id) w.act(id); else w.rest();
  };
  const later = (id: T | null, ms: number) => { clearTimeout(t); t = window.setTimeout(() => show(id), ms); };
  list.querySelectorAll<HTMLButtonElement>(".goal").forEach((c) => {
    const id = c.dataset.id as T;
    c.onclick = () => {
      clearTimeout(t);
      const on = w.toggle(id);
      c.setAttribute("aria-pressed", String(on));
      if (on) last = id; else if (last === id) last = null;
      // what it does stays readable while you're still on it, even as you take the tick away
      tell.textContent = w.tell(id);
      if (on) w.act(id); else w.rest();
    };
    c.onpointerenter = () => later(id, 140);
    c.onfocus = () => { if (c.matches(":focus-visible")) later(id, 140); };
  });
  list.onpointerleave = () => later(last, 380);
}
