// The hand-drawn ring round something on your screen, with a small sign under it, while he points at it
// (buddy/anims/point.ts). It lives in his window, which covers the whole screen meanwhile, and never
// takes a click: what's under it stays yours to press.
import type { Rect } from "../buddy/screens";
import "./ring.css";

const NS = "http://www.w3.org/2000/svg";

/** A loop round a w × h box, drawn the way a hand does it: not quite even, and overshooting where it
 *  closes. `k` picks one of two nearly equal drawings, so the line breathes ("boil"). */
export function loopPath(w: number, h: number, k = 0): string {
  const n = 28, rx = w / 2, ry = h / 2, pts: [number, number][] = [];
  // squarer round wide things, round round small ones
  const sq = Math.min(1, Math.max(0, (w / Math.max(h, 1) - 1.4) / 3)), e = 1 - 0.55 * sq;
  for (let i = 0; i <= n + 3; i++) {
    const a = -2.2 + (i / n) * Math.PI * 2, c = Math.cos(a), s = Math.sin(a);
    const off = 1 + 0.018 * Math.sin(a * 3 + k * 1.9) + (i > n ? 0.022 * (i - n) : 0);
    pts.push([rx * Math.sign(c) * Math.abs(c) ** e * off, ry * Math.sign(s) * Math.abs(s) ** e * off]);
  }
  let d = `M${pts[0].map((v) => v.toFixed(1)).join(" ")}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const [x, y] = pts[i], [x2, y2] = pts[i + 1];
    d += `Q${x.toFixed(1)} ${y.toFixed(1)} ${((x + x2) / 2).toFixed(1)} ${((y + y2) / 2).toFixed(1)}`;
  }
  return d;
}

/** Where the sign goes: under the ring, over it when there's no room. Near the top of the screen he's
 *  under it himself (pointspot.ts), so there it's beside it. Kept on the screen. All in CSS px. */
export function signSpot(r: Rect, sw: number, sh: number, view: { w: number; h: number }, beside = false, his: -1 | 0 | 1 = 0): { x: number; y: number; over: boolean } {
  // his hand comes in from one side (his: -1 left, 1 right): the sign keeps to the other
  const want = his < 0 ? r.x : his > 0 ? r.x + r.w - sw : r.x + r.w / 2 - sw / 2;
  const x = Math.min(view.w - sw - 8, Math.max(8, want));
  if (beside) {
    const y = Math.max(8, r.y + r.h / 2 - sh / 2), right = r.x + r.w + 10;
    if (right + sw <= view.w - 8) return { x: right, y, over: false };
    if (r.x - 10 - sw >= 8) return { x: r.x - 10 - sw, y, over: false };
  }
  const below = r.y + r.h + 10, over = below + sh > view.h - 8;
  return { x, y: over ? Math.max(8, r.y - 10 - sh) : below, over };
}

export class Ring {
  private el: HTMLElement | null = null;
  private tick = 0;

  /** `r` in CSS px of his window. */
  show(r: Rect, text: string, beside = false, his: -1 | 0 | 1 = 0) {
    this.hide();
    const pad = 9, w = Math.max(26, r.w) + pad * 2, h = Math.max(26, r.h) + pad * 2;
    const box = { x: r.x + r.w / 2 - w / 2, y: r.y + r.h / 2 - h / 2, w, h };
    const el = document.createElement("div");
    el.className = "here";
    const svg = document.createElementNS(NS, "svg");
    svg.setAttribute("style", `left:${box.x}px;top:${box.y}px;width:${w}px;height:${h}px`);
    svg.setAttribute("viewBox", `${-w / 2} ${-h / 2} ${w} ${h}`);
    const paths = ["here-halo", "here-ink"].map((c) => {
      const p = document.createElementNS(NS, "path");
      p.setAttribute("class", c); p.setAttribute("pathLength", "1"); p.setAttribute("d", loopPath(w, h));
      svg.appendChild(p);
      return p;
    });
    const sign = document.createElement("div");
    sign.className = "here-sign";
    sign.textContent = text;
    sign.setAttribute("role", "status");
    el.append(svg, sign);
    if (beside) document.body.append(el);
    else document.body.prepend(el); // under him: his finger is never behind the sign
    const at = signSpot(box, sign.offsetWidth, sign.offsetHeight, { w: innerWidth, h: innerHeight }, beside, his);
    sign.style.left = `${at.x}px`; sign.style.top = `${at.y}px`;
    sign.classList.toggle("over", at.over);
    void el.offsetWidth;
    el.classList.add("show");
    this.el = el;
    if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
      let k = 0;
      this.tick = window.setInterval(() => { k = 1 - k; const d = loopPath(w, h, k); for (const p of paths) p.setAttribute("d", d); }, 260);
    }
  }

  hide() {
    clearInterval(this.tick);
    const el = this.el;
    this.el = null;
    if (!el) return;
    el.classList.remove("show");
    el.classList.add("gone");
    setTimeout(() => el.remove(), 220);
  }
}
