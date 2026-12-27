// Dev-only: paint the four Focus faces in a 2×2 for screenshots.
import "../panel/panel.css";
import { mountFocusDial } from "../panel/focusdial";
import type { FocusFace, FocusDialTheme } from "../shared/focusdial";
import type { FocusState } from "../services/focus";

const faces: { face: FocusFace; theme: FocusDialTheme; label: string; left: number }[] = [
  { face: "dots", theme: "dark", label: "Dotted radial · Dark", left: 0.62 },
  { face: "arc", theme: "dark", label: "Sweeping arc · Dark", left: 0.74 },
  { face: "wave", theme: "ink", label: "Liquid wave · Paper", left: 0.58 },
  { face: "breathe", theme: "dark", label: "Breathing rings · Dark", left: 0.68 },
];

const grid = document.getElementById("grid")!;
const total = 25 * 60_000;

for (const item of faces) {
  const fig = document.createElement("figure");
  const host = document.createElement("div");
  host.className = "focus-dial";
  host.dataset.face = item.face;
  host.dataset.theme = item.theme;
  host.innerHTML = `<svg viewBox="0 0 200 200"></svg><div class="fd-label"><b>25:00</b><small>Focus</small><em>100%</em></div>`;
  fig.append(host);
  const cap = document.createElement("figcaption");
  cap.textContent = item.label;
  fig.append(cap);
  grid.append(fig);
  const remaining = Math.round(total * item.left);
  const st: FocusState = { phase: "work", endsAt: Date.now() + remaining, remaining, total, round: 1, rounds: 4, paused: false };
  mountFocusDial(host, item.face, item.theme).render(st, 25);
}

(window as any).previewReady = true;
