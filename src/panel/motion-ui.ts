// DOM wiring for fold, router bar, odometer, and dust delete. Pure timing lives in shared/motion.ts.
import {
  DUST_MS, ODO_MS, catTotal, digitDiff, dustPalette, foldDelay, groupDayCats, odoDigits, reelMove,
  tuckLabel, type CatSlice,
} from "../shared/motion";
import { fmtDur } from "../services/activity";
import { reducedMotion } from "./micro-ui";

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

const CHILL_KEY = "deskbud.inboxChill";
export const inboxChillOn = () => localStorage.getItem(CHILL_KEY) === "1";
export const setInboxChill = (on: boolean) => localStorage.setItem(CHILL_KEY, on ? "1" : "0");

/** Fold the inbox stack into a compact pill, or spring it back out. Safe to call on every paint. */
export function applyInboxFold(card: HTMLElement, count: number) {
  const fold = card.querySelector<HTMLElement>(".ag-fold");
  const pill = card.querySelector<HTMLElement>(".ag-tuck-n");
  const sw = card.querySelector<HTMLInputElement>("#agChill");
  if (!fold) return;
  const on = inboxChillOn() && count > 0;
  fold.classList.toggle("is-chill", on);
  fold.classList.toggle("is-empty", count === 0);
  if (pill) pill.textContent = tuckLabel(count);
  if (sw) sw.checked = inboxChillOn();
  card.querySelectorAll<HTMLElement>(".ag-row").forEach((row, i, all) => {
    row.style.setProperty("--d-in", `${foldDelay(i, all.length, true)}ms`);
    row.style.setProperty("--d-out", `${foldDelay(i, all.length, false)}ms`);
    row.style.setProperty("--ty", `${18 + (all.length - 1 - i) * 6}px`);
    row.style.setProperty("--sc", String(1 - (all.length - 1 - i) * 0.03));
    row.setAttribute("aria-hidden", on ? "true" : "false");
    row.querySelectorAll<HTMLElement>("button").forEach((b) => { b.tabIndex = on ? -1 : 0; });
  });
}

export function bindInboxChill(card: HTMLElement, count: () => number) {
  const sw = card.querySelector<HTMLInputElement>("#agChill");
  if (!sw || sw.dataset.bound) return;
  sw.dataset.bound = "1";
  sw.checked = inboxChillOn();
  sw.onchange = () => {
    setInboxChill(sw.checked);
    applyInboxFold(card, count());
  };
}

export function routerHtml(apps: Record<string, number>, cats: Record<string, number>): string {
  const slices = groupDayCats(apps, cats);
  if (!slices.length) return "";
  const total = Math.max(1, catTotal(slices));
  const segs = slices.map((s) =>
    `<button type="button" class="rt-seg" data-cat="${s.id}" style="flex-grow:${Math.max(1, Math.round(s.sec))}" aria-pressed="false" aria-label="${esc(s.name)} ${esc(fmtDur(s.sec))}"></button>`,
  ).join("");
  const legend = slices.map((s) =>
    `<button type="button" class="rt-leg" data-cat="${s.id}" aria-pressed="false"><i></i>${esc(s.name)}<b>${esc(fmtDur(s.sec))}</b></button>`,
  ).join("");
  const panes = slices.map((s) => paneHtml(s, total)).join("");
  return `<div class="rt" id="rtBar">
    <div class="rt-segs" role="group" aria-label="Time by category">${segs}</div>
    <div class="rt-legend">${legend}</div>
    <div class="rt-bd"><div class="rt-bd-in"><div class="rt-bd-stack">${panes}</div></div></div>
    <p class="rt-hint muted">Hover a segment to preview. Click to lock it open.</p>
  </div>`;
}

function paneHtml(s: CatSlice, total: number) {
  const pct = Math.round((s.sec / total) * 100);
  const rows = (s.apps.length ? s.apps : [[s.name, s.sec] as [string, number]]).map(([app, sec]) => {
    const w = Math.round((sec / Math.max(1, s.sec)) * 100);
    return `<div class="rt-row"><span>${esc(app)}</span><span class="rt-track"><i data-cat="${s.id}" style="width:${w}%"></i></span><b>${esc(fmtDur(sec))}</b></div>`;
  }).join("");
  return `<div class="rt-pane" data-cat="${s.id}">
    <div class="rt-bd-h"><span><i data-cat="${s.id}"></i>${esc(s.name)}</span>
      <span class="rt-meta">${esc(fmtDur(s.sec))} · ${pct}% of tracked time</span></div>
    ${rows}
  </div>`;
}

/** Hover / focus preview, click to lock. Stacked panes keep one height so scrubbing never jitters. */
export function bindRouter(root: ParentNode) {
  const bar = root.querySelector<HTMLElement>("#rtBar");
  if (!bar) return;
  const panes = [...bar.querySelectorAll<HTMLElement>(".rt-pane")];
  let hover: string | null = null;
  let locked: string | null = null;
  const paint = () => {
    const active = hover ?? locked;
    const shown = active ?? panes[0]?.dataset.cat ?? "";
    bar.classList.toggle("open", active !== null);
    bar.querySelectorAll<HTMLElement>("[data-cat]").forEach((el) => {
      if (!el.classList.contains("rt-seg") && !el.classList.contains("rt-leg")) return;
      const id = el.dataset.cat!;
      el.classList.toggle("on", active === id);
      el.classList.toggle("dim", !!active && active !== id);
      el.setAttribute("aria-pressed", String(locked === id));
    });
    panes.forEach((p) => {
      const show = p.dataset.cat === shown;
      p.classList.toggle("show", show);
      p.setAttribute("aria-hidden", String(!show));
      const meta = p.querySelector<HTMLElement>(".rt-meta");
      if (meta) {
        const base = meta.dataset.base ?? meta.textContent ?? "";
        meta.dataset.base = base.replace(/\s*Locked$/, "");
        meta.innerHTML = `${esc(meta.dataset.base)}${locked === p.dataset.cat ? " <em>Locked</em>" : ""}`;
      }
    });
    const hint = bar.querySelector(".rt-hint");
    if (hint) hint.textContent = locked ? "Click the locked segment again to release it." : "Hover a segment to preview. Click to lock it open.";
  };
  const pick = (id: string) => { locked = locked === id ? null : id; paint(); };
  bar.querySelectorAll<HTMLElement>(".rt-seg, .rt-leg").forEach((el) => {
    const id = el.dataset.cat!;
    el.addEventListener("pointerenter", () => { hover = id; paint(); });
    el.addEventListener("focus", () => { hover = id; paint(); });
    el.addEventListener("click", () => pick(id));
  });
  bar.addEventListener("pointerleave", () => { hover = null; paint(); });
  bar.addEventListener("focusout", (e) => {
    if (!bar.contains((e as FocusEvent).relatedTarget as Node)) { hover = null; paint(); }
  });
  paint();
}

const REEL = Array.from({ length: 20 }, (_, i) => `<span>${i % 10}</span>`).join("");

export function odoHtml(text: string): string {
  const inner = odoDigits(text).map(({ ch, digit }) =>
    digit
      ? `<span class="odo-d" data-d="${ch}"><span class="odo-reel">${REEL}</span></span>`
      : `<span class="odo-u">${ch === " " ? "&nbsp;" : esc(ch)}</span>`,
  ).join("");
  return `<span class="odo" data-odo="${esc(text)}" aria-label="${esc(text)}">${inner}</span>`;
}

function setReel(digit: HTMLElement, pos: number, snap: boolean) {
  const reel = digit.querySelector<HTMLElement>(".odo-reel");
  if (!reel) return;
  reel.style.transition = snap || reducedMotion() ? "none" : "";
  reel.style.transform = `translateY(${-pos * 1.2}em)`;
}

/** Snap every reel to the value already in the markup. */
export function bindOdos(root: ParentNode) {
  root.querySelectorAll<HTMLElement>(".odo").forEach((odo) => {
    odo.querySelectorAll<HTMLElement>(".odo-d").forEach((d) => setReel(d, Number(d.dataset.d) || 0, true));
  });
}

/** Roll only the digits that changed. Rebuilds when the string shape changes (9m → 10m). */
export function setOdo(host: HTMLElement, text: string) {
  let odo = host.matches(".odo") ? host : host.querySelector<HTMLElement>(".odo");
  if (!odo || (odo.dataset.odo ?? "").length !== text.length || shapeOf(odo.dataset.odo ?? "") !== shapeOf(text)) {
    host.innerHTML = odoHtml(text);
    bindOdos(host);
    return;
  }
  const prev = odo.dataset.odo ?? "";
  if (prev === text) return;
  odo.dataset.odo = text;
  odo.setAttribute("aria-label", text);
  const changed = new Set(digitDiff(prev, text));
  const digits = [...odo.querySelectorAll<HTMLElement>(".odo-d")];
  let di = 0;
  [...text].forEach((ch, i) => {
    if (ch < "0" || ch > "9") return;
    const node = digits[di++];
    if (!node) return;
    const next = Number(ch);
    const before = Number(prev[i] ?? ch);
    node.dataset.d = ch;
    if (!changed.has(i) || reducedMotion()) { setReel(node, next, true); return; }
    const move = reelMove(before, next);
    setReel(node, move.to, false);
    if (move.wrap) {
      window.setTimeout(() => setReel(node, next, true), ODO_MS);
    }
  });
}

function shapeOf(text: string) {
  return [...text].map((ch) => (ch >= "0" && ch <= "9" ? "d" : ch)).join("");
}

export function mountOdos(root: ParentNode) {
  bindOdos(root);
}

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
  const tick = (now: number) => {
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    let alive = 0;
    for (const p of parts) {
      p.life += 16;
      if (p.life < 0) { alive++; continue; }
      const t = p.life / DUST_MS;
      if (t >= 1) continue;
      alive++;
      p.x += p.vx; p.y += p.vy; p.vy += 0.06; p.vx *= 0.97;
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
