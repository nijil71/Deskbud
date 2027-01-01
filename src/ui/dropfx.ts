// A brief, static format acknowledgement; the import result supplies persistent status.
import "./dropfx.css";
import { CHIP_MS, chipsForDrop } from "../shared/motion";

export function playDropFx(zone: HTMLElement, labels: string[], host: HTMLElement = zone.parentElement ?? zone): void {
  host.querySelectorAll(":scope > .drop-burst").forEach((element: Element): void => element.remove());
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const burst = document.createElement("div");
  burst.className = "drop-burst"; burst.setAttribute("aria-hidden", "true");
  const zoneRect = zone.getBoundingClientRect(), hostRect = host.getBoundingClientRect();
  const scale = hostRect.width / (host.offsetWidth || hostRect.width) || 1;
  burst.style.left = `${Math.round((zoneRect.left - hostRect.left + zoneRect.width / 2) / scale)}px`;
  burst.style.top = `${Math.round((zoneRect.top - hostRect.top + zoneRect.height * 0.42) / scale)}px`;
  chipsForDrop(labels).forEach((chip: { label: string }): void => {
    const element = document.createElement("span"); element.className = "drop-chip"; element.textContent = chip.label; burst.appendChild(element);
  });
  if (getComputedStyle(host).position === "static") host.style.position = "relative";
  host.appendChild(burst);
  window.setTimeout((): void => burst.remove(), CHIP_MS);
}
