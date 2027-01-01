// Tiny pooled particle system for Zzz, hearts, notes, sweat, stars, confetti, steam…
const NS = "http://www.w3.org/2000/svg";

export type FxKind = "z" | "heart" | "note" | "sweat" | "star" | "confetti" | "steam" | "spark" | "dust" | "bang" | "q" | "bulb" | "drop" | "flake" | "ball" | "flame" | "smoke" | "ring" | "zip" | "spark2" | "doc";

// Ink marks get an edge in the paper colour: plain ink vanished on his black hair and on dark wallpapers.
const EDGE = `stroke="var(--paper)" stroke-width="5" stroke-linejoin="round" paint-order="stroke"`;
const edged = (d: string, w: number, more = "") =>
  `<path d="${d}" fill="none" stroke="var(--paper)" stroke-width="${w + 3}" stroke-linecap="round"/><path d="${d}" fill="none" stroke="var(--ink)" stroke-width="${w}" stroke-linecap="round" ${more}/>`;

const GLYPH: Record<FxKind, string> = {
  z: `<text font-size="18" font-weight="900" fill="var(--ink)" ${EDGE} text-anchor="middle">Z</text>`,
  heart: `<path d="M0 6 C-10 -2 -6 -10 0 -5 C6 -10 10 -2 0 6z" fill="#e5484d" stroke="var(--ink)" stroke-width="1.6"/>`,
  note: edged("M-3 4 a3.5 3 0 1 1 0.1 0 M0.3 4 V-9 l7 2", 2.2) + `<ellipse cx="-3" cy="1" rx="3.6" ry="3" fill="var(--ink)"/>`,
  sweat: `<path d="M0 -6 Q5 1 3 4 Q0 7 -3 4 Q-5 1 0 -6z" fill="#7cc4f5" stroke="var(--ink)" stroke-width="1.6"/>`,
  star: `<path d="M0 -7 l2 4.5 5 .6 -3.7 3.4 1 5 -4.3 -2.5 -4.3 2.5 1 -5 -3.7 -3.4 5 -.6z" fill="#f4c542" stroke="var(--ink)" stroke-width="1.4"/>`,
  confetti: `<rect x="-3" y="-1.5" width="6" height="3" rx="1"/>`,
  steam: edged("M0 6 q-4 -4 0 -8 q4 -4 0 -8", 2.2),
  spark: edged("M0 -6 V6 M-6 0 H6", 2.4),
  dust: `<circle r="4" fill="var(--paper)" stroke="var(--ink)" stroke-width="1.6"/>`,
  bang: `<text font-size="30" font-weight="900" fill="var(--ink)" ${EDGE} text-anchor="middle">!</text>`,
  q: `<text font-size="28" font-weight="900" fill="var(--ink)" ${EDGE} text-anchor="middle">?</text>`,
  bulb: `<g><circle cy="-4" r="7" fill="#f4c542" stroke="var(--ink)" stroke-width="2"/><rect x="-3.5" y="3" width="7" height="5" rx="1" fill="var(--ink)"/></g>`,
  drop: `<path d="M0 -4 Q2 1 0 3 Q-2 1 0 -4z" fill="#7cc4f5"/>`,
  flake: `<path d="M0 -5 V5 M-4.3 -2.5 L4.3 2.5 M-4.3 2.5 L4.3 -2.5" stroke="#9cc9ee" stroke-width="1.8" stroke-linecap="round"/>`,
  ball: `<circle r="6" fill="var(--accent)" stroke="var(--ink)" stroke-width="2.4"/>`,
  flame: `<g><path d="M0 -10 Q7 -2 6 4 Q4 10 0 10 Q-4 10 -6 4 Q-7 -2 0 -10z" fill="#ff8a3d" stroke="var(--ink)" stroke-width="1.6"/><path d="M0 -2 Q3 2 2 5 Q0 8 -2 5 Q-3 2 0 -2z" fill="#ffd84a"/></g>`,
  smoke: `<circle r="7" fill="#d9dde2" stroke="var(--ink)" stroke-width="1.4" opacity=".85"/>`,
  ring: `<ellipse rx="16" ry="4" fill="none" stroke="var(--ink)" stroke-width="2.2" vector-effect="non-scaling-stroke" opacity=".7"/>`,
  zip: edged("M-14 0 H14", 2.4),
  doc: `<g><path d="M-8 -10 h11 l5 5 v15 h-16z" fill="var(--paper)" stroke="var(--ink)" stroke-width="1.8" stroke-linejoin="round"/><path d="M-4 -3 h8 M-4 1 h8 M-4 5 h6" stroke="var(--ink)" stroke-width="1.4" stroke-linecap="round"/></g>`,
  spark2: `<path d="M0 -7 V7 M-7 0 H7 M-5 -5 L5 5 M-5 5 L5 -5" stroke="#f4c542" stroke-width="2.4" stroke-linecap="round"/>`,
};
const CONFETTI = ["#e5484d", "#f4c542", "#46a758", "#3e63dd", "#8e4ec6"];

interface P {
  el: SVGGElement; on: boolean; kind: FxKind;
  x: number; y: number; vx: number; vy: number; g: number;
  life: number; max: number; rot: number; vr: number; s: number; s1: number; wob: number;
}

export interface EmitOpts { vx?: number; vy?: number; g?: number; life?: number; s?: number; s1?: number; vr?: number; wob?: number; }

export class Fx {
  private pool: P[] = [];
  constructor(private layer: SVGGElement) {}

  get needsMidFrame(): boolean { return this.pool.some((particle: P): boolean => particle.on && particle.kind !== "z"); }
  get active() { return this.pool.some((p) => p.on); }

  emit(kind: FxKind, x: number, y: number, o: EmitOpts = {}) {
    let p = this.pool.find((q) => !q.on);
    if (!p) {
      if (this.pool.length >= 80) return;
      const el = document.createElementNS(NS, "g") as SVGGElement;
      this.layer.appendChild(el);
      p = { el, on: false, kind: "z", x: 0, y: 0, vx: 0, vy: 0, g: 0, life: 0, max: 1, rot: 0, vr: 0, s: 1, s1: 1, wob: 0 };
      this.pool.push(p);
    }
    if (p.kind !== kind || !p.el.innerHTML) p.el.innerHTML = GLYPH[kind];
    if (kind === "confetti") (p.el.firstElementChild as SVGElement).setAttribute("fill", CONFETTI[(Math.random() * 5) | 0]);
    Object.assign(p, {
      on: true, kind, x, y, vx: o.vx ?? 0, vy: o.vy ?? -20, g: o.g ?? 0, life: 0, max: o.life ?? 1.4,
      rot: 0, vr: o.vr ?? 0, s: o.s ?? 1, s1: o.s1 ?? o.s ?? 1, wob: o.wob ?? 0,
    });
    p.el.style.display = "";
  }

  burst(kind: FxKind, x: number, y: number, n: number, speed = 90) {
    for (let i = 0; i < n; i++) {
      const a = -Math.PI / 2 + (Math.random() - 0.5) * Math.PI * 1.2;
      const v = speed * (0.6 + Math.random() * 0.6);
      this.emit(kind, x, y, { vx: Math.cos(a) * v, vy: Math.sin(a) * v, g: 260, life: 1.1 + Math.random() * 0.6, vr: (Math.random() - 0.5) * 720, s: 0.8 + Math.random() * 0.5 });
    }
  }

  /** Burst out in a ring (fireworks): n particles evenly round, a little gravity. */
  ring(kind: FxKind, x: number, y: number, n: number, speed = 120, life = 1.2) {
    for (let i = 0; i < n; i++) {
      const a = (i / n) * Math.PI * 2 + Math.random() * 0.2;
      this.emit(kind, x, y, { vx: Math.cos(a) * speed, vy: Math.sin(a) * speed, g: 60, life: life * (0.8 + Math.random() * 0.4), vr: (Math.random() - 0.5) * 400, s: 0.9, s1: 0.5 });
    }
  }

  /** The buddy's box moved by (dx, dy) rig px: move live particles the other way, so trails stay
   *  where they were left in the sky instead of following him. */
  shift(dx: number, dy: number) {
    if (!dx && !dy) return;
    for (const p of this.pool) if (p.on) { p.x -= dx; p.y -= dy; }
  }

  clear() { for (const p of this.pool) { p.on = false; p.el.style.display = "none"; } }

  update(dt: number) {
    for (const p of this.pool) {
      if (!p.on) continue;
      p.life += dt;
      if (p.life >= p.max) { p.on = false; p.el.style.display = "none"; continue; }
      p.vy += p.g * dt;
      p.x += p.vx * dt + (p.wob ? Math.sin(p.life * 6) * p.wob * dt : 0);
      p.y += p.vy * dt;
      p.rot += p.vr * dt;
      const k = p.life / p.max;
      const s = p.s + (p.s1 - p.s) * k;
      const pop = Math.min(1, p.life * 8);
      const op = k > 0.7 ? 1 - (k - 0.7) / 0.3 : 1;
      p.el.setAttribute("transform", `translate(${p.x.toFixed(1)},${p.y.toFixed(1)}) rotate(${p.rot.toFixed(0)}) scale(${(s * pop).toFixed(2)})`);
      p.el.setAttribute("opacity", op.toFixed(2));
    }
  }
}
