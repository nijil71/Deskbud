// Squish + format-chip burst for a file drop. CSS transform/opacity only; chips stay inside `host`.
import "./dropfx.css";
import { CHIP_MS, SQUISH_MS, chipsForDrop } from "../shared/motion";

const reduced = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

export function playDropFx(zone: HTMLElement, labels: string[], host: HTMLElement = zone.parentElement ?? zone) {
  zone.classList.remove("squish");
  void zone.offsetWidth;
  if (!reduced()) zone.classList.add("squish");
  window.setTimeout(() => zone.classList.remove("squish"), SQUISH_MS + 40);

  host.querySelectorAll(":scope > .drop-burst").forEach((n) => n.remove());
  if (reduced()) return;

  const chips = chipsForDrop(labels);
  const burst = document.createElement("div");
  burst.className = "drop-burst";
  burst.setAttribute("aria-hidden", "true");
  const zr = zone.getBoundingClientRect();
  const hr = host.getBoundingClientRect();
  const k = hr.width / (host.offsetWidth || hr.width) || 1; // the buddy's stage is scaled to his size
  burst.style.left = `${Math.round((zr.left - hr.left + zr.width / 2) / k)}px`;
  burst.style.top = `${Math.round((zr.top - hr.top + zr.height * 0.42) / k)}px`;
  const roomX = Math.max(48, Math.min(Math.max(zr.width, hr.width) / 2 - 16, 140));
  const roomY = Math.max(28, Math.min(Math.max(zr.top - hr.top, 0) + 36, 56));
  chips.forEach((c, i) => {
    const el = document.createElement("span");
    el.className = "drop-chip";
    el.textContent = c.label;
    const dx = Math.max(-roomX, Math.min(roomX, c.dx));
    const dy = Math.max(-roomY, Math.min(-12, c.dy));
    el.style.setProperty("--dx", `${dx}px`);
    el.style.setProperty("--dy", `${dy}px`);
    el.style.setProperty("--r", `${c.r}deg`);
    el.style.setProperty("--i", String(i));
    burst.appendChild(el);
  });
  const pos = getComputedStyle(host).position;
  if (pos === "static") host.style.position = "relative";
  host.appendChild(burst);
  window.setTimeout(() => burst.remove(), CHIP_MS + 80);
}
