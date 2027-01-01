export type PanelTextSize = "compact" | "comfortable" | "large";
export const PANEL_TEXT_SIZES: [PanelTextSize, string][] = [["compact", "Compact"], ["comfortable", "Comfortable"], ["large", "Large"]];

export function normalizePanelTextSize(value: unknown): PanelTextSize {
  return value === "compact" || value === "large" ? value : "comfortable";
}
export function applyPanelTextSize(value: unknown): void {
  document.documentElement.dataset.panelText = normalizePanelTextSize(value);
}

/** Wrap the existing tab strip; keep its buttons and keyboard navigation intact. */
export function mountNavigationOverflow(tabs: HTMLElement): void {
  const wrapper = document.createElement("div");
  wrapper.className = "navigation-overflow";
  tabs.before(wrapper);
  const previous = document.createElement("button");
  previous.type = "button";
  previous.className = "navigation-scroll";
  previous.textContent = "‹";
  previous.setAttribute("aria-label", "Show earlier pages");
  const next = document.createElement("button");
  next.type = "button";
  next.className = "navigation-scroll";
  next.textContent = "›";
  next.setAttribute("aria-label", "Show more pages");
  wrapper.append(previous, tabs, next);
  function scrollPrevious(): void { tabs.scrollBy({ left: -tabs.clientWidth * 0.7, behavior: "instant" }); }
  function scrollNext(): void { tabs.scrollBy({ left: tabs.clientWidth * 0.7, behavior: "instant" }); }
  function update(): void {
    const overflows = matchMedia("(max-width: 640px)").matches && tabs.scrollWidth > tabs.clientWidth + 2;
    previous.hidden = !overflows;
    next.hidden = !overflows;
    previous.disabled = tabs.scrollLeft <= 1;
    next.disabled = tabs.scrollLeft + tabs.clientWidth >= tabs.scrollWidth - 2;
  }
  previous.onclick = scrollPrevious;
  next.onclick = scrollNext;
  tabs.addEventListener("scroll", update, { passive: true });
  new ResizeObserver(update).observe(tabs);
  new MutationObserver(update).observe(tabs, { childList: true });
  update();
}
