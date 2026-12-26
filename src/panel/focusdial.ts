// Circular Focus timer faces: dotted radial, sweeping arc, liquid wave, breathing rings.
// Motion runs on requestAnimationFrame only while the Focus tab is visible and the round is running.
import {
  DIAL_ARC_R, DIAL_CX, DIAL_CY, DIAL_DOTS, DIAL_ORBIT_R, DIAL_VIEW,
  arcCircumference, arcDashoffset, arcLead, dialStatus, dotPoint, dotsLit, formatDialTime,
  remainingFrac, waveFillPath, waveLevel, waveStrokePath, wavyRingPath,
  type FocusDialTheme, type FocusFace,
} from "../shared/focusdial";
import type { FocusState } from "../services/focus";

const NS = "http://www.w3.org/2000/svg";
const ARC_C = arcCircumference(DIAL_ARC_R);

export interface DialPaint {
  face: FocusFace;
  theme: FocusDialTheme;
  remaining: number;
  total: number;
  idle: boolean;
  paused: boolean;
  phase: string;
  workMin: number;
  now: number;
  motion: boolean;
}

let clipSeq = 0;

function el<K extends keyof SVGElementTagNameMap>(name: K, attrs: Record<string, string> = {}): SVGElementTagNameMap[K] {
  const n = document.createElementNS(NS, name);
  for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, v);
  return n;
}

function reducedMotion() {
  return matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Draw one face into an existing SVG. Safe to call every animation frame. */
export function paintDial(svg: SVGSVGElement, p: DialPaint) {
  const face = p.face;
  if (svg.dataset.face !== face || svg.dataset.theme !== p.theme) buildFace(svg, face, p.theme);
  const left = remainingFrac(p.remaining, p.total, p.idle);
  const motion = p.motion && !p.paused && !p.idle;
  if (face === "dots") paintDots(svg, left);
  else if (face === "arc") paintArc(svg, left);
  else if (face === "wave") paintWave(svg, left, motion ? p.now : 0);
  else paintBreathe(svg, left, motion ? p.now : 0, p.phase === "short" || p.phase === "long");
}

function buildFace(svg: SVGSVGElement, face: FocusFace, theme: FocusDialTheme) {
  svg.replaceChildren();
  svg.dataset.face = face;
  svg.dataset.theme = theme;
  svg.setAttribute("viewBox", `0 0 ${DIAL_VIEW} ${DIAL_VIEW}`);
  svg.setAttribute("aria-hidden", "true");
  svg.append(el("circle", { class: "fd-face", cx: String(DIAL_CX), cy: String(DIAL_CY), r: "96" }));
  if (face === "dots") buildDots(svg);
  else if (face === "arc") buildArc(svg);
  else if (face === "wave") buildWave(svg);
  else buildBreathe(svg);
}

function buildDots(svg: SVGSVGElement) {
  const g = el("g", { class: "fd-dots" });
  for (let i = 0; i < DIAL_DOTS; i++) {
    const { x, y } = dotPoint(i);
    g.append(el("circle", { class: "fd-dot", cx: x.toFixed(2), cy: y.toFixed(2), r: "2.55", "data-i": String(i) }));
  }
  svg.append(g);
}

function paintDots(svg: SVGSVGElement, left: number) {
  const lit = dotsLit(left);
  svg.querySelectorAll<SVGCircleElement>(".fd-dot").forEach((d) => {
    d.classList.toggle("on", Number(d.dataset.i) < lit);
  });
}

function buildArc(svg: SVGSVGElement) {
  svg.append(
    el("circle", { class: "fd-track", cx: String(DIAL_CX), cy: String(DIAL_CY), r: String(DIAL_ARC_R) }),
    el("circle", {
      class: "fd-arc", cx: String(DIAL_CX), cy: String(DIAL_CY), r: String(DIAL_ARC_R),
      transform: `rotate(-90 ${DIAL_CX} ${DIAL_CY})`,
      "stroke-dasharray": String(ARC_C),
      "stroke-dashoffset": "0",
    }),
    el("circle", { class: "fd-lead-glow", cx: String(DIAL_CX), cy: String(DIAL_CY - DIAL_ARC_R), r: "7.2" }),
    el("circle", { class: "fd-lead", cx: String(DIAL_CX), cy: String(DIAL_CY - DIAL_ARC_R), r: "4.4" }),
  );
}

function paintArc(svg: SVGSVGElement, left: number) {
  const arc = svg.querySelector<SVGCircleElement>(".fd-arc");
  const lead = svg.querySelector<SVGCircleElement>(".fd-lead");
  const glow = svg.querySelector<SVGCircleElement>(".fd-lead-glow");
  if (!arc || !lead || !glow) return;
  arc.style.strokeDashoffset = String(arcDashoffset(left, ARC_C));
  const { x, y } = arcLead(DIAL_CX, DIAL_CY, DIAL_ARC_R, left);
  for (const c of [lead, glow]) {
    c.setAttribute("cx", x.toFixed(2));
    c.setAttribute("cy", y.toFixed(2));
  }
}

function buildWave(svg: SVGSVGElement) {
  const id = `fd-clip-${++clipSeq}`;
  const defs = el("defs");
  const clip = el("clipPath", { id });
  clip.append(el("circle", { cx: String(DIAL_CX), cy: String(DIAL_CY), r: "90" }));
  defs.append(clip);
  const body = el("g", { class: "fd-wave", "clip-path": `url(#${id})` });
  body.append(el("path", { class: "fd-wave-fill" }));
  for (let i = 0; i < 14; i++) body.append(el("path", { class: "fd-wave-line", "data-i": String(i) }));
  svg.append(defs, body, el("circle", { class: "fd-wave-rim", cx: String(DIAL_CX), cy: String(DIAL_CY), r: "90" }));
}

function paintWave(svg: SVGSVGElement, left: number, now: number) {
  const level = waveLevel(left);
  const t = now / 1000;
  svg.querySelector(".fd-wave-fill")?.setAttribute("d", waveFillPath(level, t * 0.7, 3.2, 3));
  svg.querySelectorAll<SVGPathElement>(".fd-wave-line").forEach((p) => {
    const i = Number(p.dataset.i);
    p.setAttribute("d", waveStrokePath(level, t * (0.55 + i * 0.07) + i * 0.45, 1.55 + (i % 3) * 0.2, 3 + (i % 2), DIAL_VIEW, 4.2 + i * 4.6));
  });
}

function buildBreathe(svg: SVGSVGElement) {
  svg.append(
    el("circle", { class: "fd-track", cx: String(DIAL_CX), cy: String(DIAL_CY), r: String(DIAL_ORBIT_R) }),
    el("path", { class: "fd-ring fd-ring-a" }),
    el("path", { class: "fd-ring fd-ring-b" }),
    el("path", { class: "fd-ring fd-ring-c" }),
    el("circle", { class: "fd-orbit", cx: String(DIAL_CX), cy: String(DIAL_CY - DIAL_ORBIT_R), r: "4.2" }),
  );
}

function paintBreathe(svg: SVGSVGElement, left: number, now: number, brk: boolean) {
  const t = now / 1000;
  const period = brk ? 5.6 : 3.8;
  const pulse = now ? 0.5 + 0.5 * Math.sin((t / period) * Math.PI * 2) : 0.5;
  const rings: [string, number, number, number][] = [
    [".fd-ring-a", 52 + pulse * 2.0, 5, 1.15 + pulse * 0.35],
    [".fd-ring-b", 64 + pulse * 2.2, 6, 1.3 + pulse * 0.4],
    [".fd-ring-c", 76 + pulse * 2.4, 7, 1.45 + pulse * 0.4],
  ];
  rings.forEach(([sel, r, lobes, amp], i) => {
    svg.querySelector(sel)?.setAttribute("d", wavyRingPath(DIAL_CX, DIAL_CY, r, lobes, amp, t * (0.6 + i * 0.15)));
  });
  const orbit = svg.querySelector<SVGCircleElement>(".fd-orbit");
  if (!orbit) return;
  const { x, y } = arcLead(DIAL_CX, DIAL_CY, DIAL_ORBIT_R, left);
  orbit.setAttribute("cx", x.toFixed(2));
  orbit.setAttribute("cy", y.toFixed(2));
}

export interface FocusDialHandle {
  setFace: (face: FocusFace) => void;
  setTheme: (theme: FocusDialTheme) => void;
  render: (st: FocusState, workMin: number) => void;
  destroy: () => void;
}

/** Mount a live dial in `host`. RAF runs only while the round is running and the host is on screen. */
export function mountFocusDial(host: HTMLElement, face: FocusFace, theme: FocusDialTheme): FocusDialHandle {
  const svg = host.querySelector("svg")!;
  const timeEl = host.querySelector<HTMLElement>(".fd-label b")!;
  const statusEl = host.querySelector<HTMLElement>(".fd-label small")!;
  const pctEl = host.querySelector<HTMLElement>(".fd-label em");
  let curFace = face, curTheme = theme;
  let last: FocusState = { phase: "idle", endsAt: 0, remaining: 0, total: 1, round: 1, rounds: 4, paused: false };
  let workMin = 25;
  let raf = 0;
  let visible = true;

  const remainingNow = (st: FocusState) =>
    st.paused || st.phase === "idle" ? st.remaining : Math.max(0, st.endsAt - Date.now());

  const paint = (now: number) => {
    const idle = last.phase === "idle";
    const rem = idle ? workMin * 60_000 : remainingNow(last);
    const total = idle ? workMin * 60_000 : Math.max(1, last.total);
    const left = remainingFrac(rem, total, idle);
    host.dataset.face = curFace;
    host.dataset.theme = curTheme;
    host.classList.toggle("brk", last.phase === "short" || last.phase === "long");
    host.classList.toggle("paused", last.paused);
    paintDial(svg, {
      face: curFace, theme: curTheme, remaining: rem, total, idle, paused: last.paused,
      phase: last.phase, workMin, now, motion: !reducedMotion(),
    });
    timeEl.textContent = idle ? formatDialTime(workMin * 60_000) : formatDialTime(rem);
    statusEl.textContent = dialStatus(last.phase, last.paused);
    if (pctEl) pctEl.textContent = `${Math.round(left * 100)}%`;
  };

  const stop = () => {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
  };

  const loop = (now: number) => {
    raf = 0;
    if (!visible || document.hidden || last.phase === "idle" || last.paused) {
      paint(now);
      return;
    }
    paint(now);
    raf = requestAnimationFrame(loop);
  };

  const kick = () => {
    stop();
    if (visible && !document.hidden && last.phase !== "idle" && !last.paused) raf = requestAnimationFrame(loop);
    else paint(performance.now());
  };

  const onVis = () => kick();
  document.addEventListener("visibilitychange", onVis);
  const io = new IntersectionObserver((entries) => {
    visible = entries.some((e) => e.isIntersecting);
    kick();
  }, { threshold: 0.05 });
  io.observe(host);

  paint(performance.now());

  return {
    setFace: (f) => { curFace = f; paint(performance.now()); },
    setTheme: (t) => { curTheme = t; paint(performance.now()); },
    render: (st, min) => { last = st; workMin = min; kick(); },
    destroy: () => {
      stop();
      io.disconnect();
      document.removeEventListener("visibilitychange", onVis);
    },
  };
}
