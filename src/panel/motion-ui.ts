// DOM wiring for tuck away, the time bar, the odometer and dust delete. Pure logic lives in shared/motion.ts.
import {
  DUST_MS, ODO_MS, canFilter, catApps, daySlices, dustPalette, foldDelay, odoDigits, reelMove, tuckLabel, type CatId,
} from "../shared/motion";
import { fmtDur, type DayLog } from "../services/activity";
import { icon } from "../shared/icons";
import { reducedMotion } from "./micro-ui";

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

// ------------------------------------------------------------------ tuck away

const TUCK_KEY = "deskbud.inboxTuck";
const tuckOn = () => localStorage.getItem(TUCK_KEY) === "1";

/** The part of the inbox that can be tucked into a pill. The pill opens it again. */
export const tuckHtml = (list: string) => (list ? `<div class="ag-fold">
    <div class="ag-fold-in">${list}</div>
    <div class="ag-tucked"><button type="button" class="ag-tucked-lab" title="Show them again">${icon("leaf")}<span></span></button></div>
  </div>` : "");

/** Fold or open the stack to match the switch. Safe to call on every paint. */
export function applyTuck(card: HTMLElement) {
  const on = tuckOn();
  const sw = card.querySelector<HTMLInputElement>("#agTuck");
  if (sw) sw.checked = on;
  const fold = card.querySelector<HTMLElement>(".ag-fold");
  if (!fold) return;
  const rows = [...fold.querySelectorAll<HTMLElement>(".ag-row")], n = rows.length;
  const tucked = on && n > 0;
  rows.forEach((row, i) => {
    row.style.setProperty("--d-in", `${foldDelay(i, n, true)}ms`);
    row.style.setProperty("--d-out", `${foldDelay(i, n, false)}ms`);
    row.style.setProperty("--ty", `${18 + (n - 1 - i) * 6}px`);
    row.style.setProperty("--sc", String(1 - (n - 1 - i) * 0.03));
  });
  fold.classList.toggle("is-tucked", tucked);
  fold.querySelector<HTMLElement>(".ag-fold-in")!.inert = tucked;
  const pill = fold.querySelector<HTMLElement>(".ag-tucked")!;
  pill.inert = !tucked;
  pill.querySelector("span")!.textContent = tuckLabel(n);
}

export function bindTuck(card: HTMLElement) {
  const sw = card.querySelector<HTMLInputElement>("#agTuck");
  if (!sw) return;
  const set = (on: boolean) => { localStorage.setItem(TUCK_KEY, on ? "1" : "0"); applyTuck(card); };
  sw.onchange = () => set(sw.checked);
  card.addEventListener("click", (e) => {
    if (!(e.target as HTMLElement).closest(".ag-tucked-lab")) return;
    set(false);
    sw.focus({ preventScroll: true }); // the pill you pressed is gone
  });
}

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

/** Where each reel is heading (0–19), and the timer that brings it back to the first half. */
const reels = new WeakMap<HTMLElement, { at: number; settle: number }>();
const shapeOf = (text: string) => text.replace(/[0-9]/g, "0");

/** Roll the digits that changed. A number with another shape (9m → 10m) is simply shown. */
export function setOdo(host: HTMLElement, text: string) {
  const odo = host.querySelector<HTMLElement>(".odo");
  const prev = odo?.dataset.odo ?? "";
  if (prev === text) return;
  if (!odo || shapeOf(prev) !== shapeOf(text) || reducedMotion()) { host.innerHTML = odoHtml(text); return; }
  odo.dataset.odo = text;
  odo.querySelector(".sr-only")!.textContent = text;
  const nodes = [...odo.querySelectorAll<HTMLElement>(".odo-reel")];
  const was = prev.match(/[0-9]/g) ?? [], now = text.match(/[0-9]/g) ?? [];
  nodes.forEach((reel, i) => {
    if (was[i] === now[i]) return;
    const old = reels.get(reel);
    window.clearTimeout(old?.settle);
    const go = (pos: number, snap: boolean) => {
      reel.style.transition = snap ? "none" : "";
      reel.style.transform = `translateY(${-pos * 1.2}em)`;
    };
    const move = reelMove(old?.at ?? Number(was[i]), Number(now[i]));
    go(move.to, move.jump);
    const state = { at: move.to, settle: 0 };
    if (move.to !== move.settle) state.settle = window.setTimeout(() => { go(move.settle, true); state.at = move.settle; }, ODO_MS + 40);
    reels.set(reel, state);
  });
}

// ------------------------------------------------------------------ dust

interface Speck { x: number; y: number; vx: number; vy: number; s: number; c: string; life: number }

/** Particle dissolve + collapse. Canvas is removed as soon as the specks die. */
export function dustAway(el: HTMLElement): Promise<void> {
  if (reducedMotion()) { el.remove(); return Promise.resolve(); }
  const host = el.parentElement ?? el;
  const hr = host.getBoundingClientRect();
  const rr = el.getBoundingClientRect();
  const cs = getComputedStyle(document.documentElement);
  const palette = dustPalette((name) => cs.getPropertyValue(name) || getComputedStyle(el).getPropertyValue(name));
  const dpr = window.devicePixelRatio || 1;
  const pad = 28;
  const cv = document.createElement("canvas");
  cv.className = "dust-cv";
  cv.setAttribute("aria-hidden", "true");
  const w = Math.round(Math.max(hr.width, rr.width) + pad * 2);
  const h = Math.round(rr.height + pad * 2);
  cv.width = Math.round(w * dpr);
  cv.height = Math.round(h * dpr);
  cv.style.width = `${w}px`;
  cv.style.height = `${h}px`;
  cv.style.left = `${Math.round(rr.left - pad)}px`;
  cv.style.top = `${Math.round(rr.top - pad)}px`;
  document.body.appendChild(cv);
  const ctx = cv.getContext("2d");
  const parts: Speck[] = [];
  const cols = Math.max(4, Math.ceil(rr.width / 8));
  const rows = 5;
  for (let y = 0; y < rows; y++) {
    for (let x = 0; x < cols; x++) {
      if (Math.random() < 0.28) continue;
      parts.push({
        x: pad + (x + Math.random()) * (rr.width / cols),
        y: pad + (y + Math.random()) * (rr.height / rows),
        vx: 0.45 + Math.random() * 1.5,
        vy: -1.05 + Math.random() * 1.2,
        s: 1.3 + Math.random() * 1.7,
        c: palette[Math.floor(Math.random() * palette.length)]!,
        life: -((x / cols) * 70) - Math.random() * 18,
      });
    }
  }
  el.classList.add("dusting");
  const h0 = rr.height;
  const st = getComputedStyle(el);
  el.style.height = `${h0}px`;
  el.style.marginTop = st.marginTop;
  el.style.marginBottom = st.marginBottom;
  el.style.overflow = "hidden";
  el.classList.add("collapsing");

  let raf = 0;
  const t0 = performance.now();
  let last = t0;
  const tick = (now: number) => {
    if (!ctx) return;
    const dt = Math.max(0, now - last), k = dt / (1000 / 60); // the same dust at 30 or 144 Hz
    last = now;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    let alive = 0;
    for (const p of parts) {
      p.life += dt;
      if (p.life < 0) { alive++; continue; }
      const t = p.life / DUST_MS;
      if (t >= 1) continue;
      alive++;
      p.x += p.vx * k; p.y += p.vy * k + 0.03 * k * k; p.vy += 0.06 * k; p.vx *= 0.97 ** k;
      ctx.globalAlpha = 1 - t * t;
      ctx.fillStyle = p.c;
      const s = p.s * (1 - t * 0.5);
      ctx.fillRect(p.x, p.y, s, s);
    }
    ctx.globalAlpha = 1;
    if (alive && now - t0 < DUST_MS + 160) raf = requestAnimationFrame(tick);
    else { cancelAnimationFrame(raf); cv.remove(); }
  };
  raf = requestAnimationFrame(tick);

  return new Promise((res) => {
    requestAnimationFrame(() => {
      el.style.height = "0px";
      el.style.marginTop = "0px";
      el.style.marginBottom = "0px";
      el.style.paddingTop = "0px";
      el.style.paddingBottom = "0px";
      el.style.opacity = "0";
      el.style.borderWidth = "0px";
      window.setTimeout(() => { cv.remove(); el.remove(); res(); }, DUST_MS + 40);
    });
  });
}
