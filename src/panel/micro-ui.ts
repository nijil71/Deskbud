// Panel wiring for the micro-interactions: sliding pills, copy-icon swap, collapse, hold-to-confirm,
// error shake, and warm-up tooltips. Pure timing and geometry live in shared/micro.ts.
import { icon } from "../shared/icons";
import {
  COLLAPSE_MS, COPY_HOLD_MS, HOLD_DRAIN_MS, HOLD_MS, SHAKE_MS, TIP_FIRST_MS,
  holdDown, holdIdle, holdProgress, holdTick, holdUp, keepPill, pillBox, tipLeave, tipRestatesLabel, tipShow, tipWait,
  type Hold, type TipWarmth,
} from "../shared/micro";

export const reducedMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Copy icon that can cross-blur into a check, without changing the button's size. */
export const copySwap = () =>
  `<span class="ico-swap" aria-hidden="true"><span class="ico-from">${icon("copy")}</span><span class="ico-to">${icon("check")}</span></span>`;

export function flashCopied(btn: HTMLElement) {
  btn.classList.add("copied");
  window.setTimeout(() => btn.classList.remove("copied"), COPY_HOLD_MS);
}

export function shake(el: HTMLElement | null | undefined) {
  if (!el) return;
  el.classList.remove("shake");
  void el.offsetWidth;
  el.classList.add("shake");
  window.setTimeout(() => el.classList.remove("shake"), SHAKE_MS + 40);
}

/** Fade a row out and collapse its height so the ones below glide up. */
export function collapseAway(el: HTMLElement): Promise<void> {
  if (reducedMotion()) { el.remove(); return Promise.resolve(); }
  const h = el.getBoundingClientRect().height;
  const cs = getComputedStyle(el);
  el.style.height = `${h}px`;
  el.style.marginTop = cs.marginTop;
  el.style.marginBottom = cs.marginBottom;
  el.style.overflow = "hidden";
  el.classList.add("collapsing");
  return new Promise((res) => {
    requestAnimationFrame(() => {
      el.style.height = "0px";
      el.style.marginTop = "0px";
      el.style.marginBottom = "0px";
      el.style.paddingTop = "0px";
      el.style.paddingBottom = "0px";
      el.style.opacity = "0";
      el.style.borderWidth = "0px";
      window.setTimeout(() => { el.remove(); res(); }, COLLAPSE_MS);
    });
  });
}

export interface PillHandle { place: (snap?: boolean) => void; destroy: () => void }

/** A gliding active pill behind the selected item in a tab strip or settings list. */
export function mountPill(track: HTMLElement, itemSel: string, cls = "tab-pill"): PillHandle {
  track.classList.add("has-pill");
  const ensure = () => {
    let pill = track.querySelector<HTMLElement>(`:scope > .${cls}`);
    if (!pill) {
      pill = document.createElement("i");
      pill.className = cls;
      pill.setAttribute("aria-hidden", "true");
      track.prepend(pill);
    }
    return pill;
  };
  let pill = ensure();
  let snapped = false;
  let retries = 0;
  const place = (snap = false) => {
    pill = ensure();
    const on = track.querySelector<HTMLElement>(`${itemSel}.on, ${itemSel}[aria-current="page"]`);
    const ir = on?.getBoundingClientRect();
    if (!on || getComputedStyle(on).display === "none" || !keepPill(true, ir!.width, ir!.height)) {
      // a layout pass can briefly report a 0×0 tab; try again instead of dropping the pill
      if (on && getComputedStyle(on).display !== "none" && retries < 8) {
        retries++;
        requestAnimationFrame(() => place(true));
      } else if (!on || getComputedStyle(on).display === "none") {
        pill!.hidden = true;
      }
      return;
    }
    retries = 0;
    pill!.hidden = false;
    const tr = track.getBoundingClientRect();
    const box = pillBox(
      { left: tr.left, top: tr.top, scrollLeft: track.scrollLeft, scrollTop: track.scrollTop },
      { left: ir!.left, top: ir!.top, width: ir!.width, height: ir!.height },
    );
    if (snap || !snapped || reducedMotion()) pill!.classList.add("snap");
    pill!.style.width = `${box.w}px`;
    pill!.style.height = `${box.h}px`;
    pill!.style.transform = `translate(${box.x}px, ${box.y}px)`;
    if (!snapped) {
      snapped = true;
      requestAnimationFrame(() => pill!.classList.remove("snap"));
    } else if (snap || reducedMotion()) {
      requestAnimationFrame(() => pill!.classList.remove("snap"));
    }
  };
  const ro = new ResizeObserver(() => place(true));
  ro.observe(track);
  track.querySelectorAll(itemSel).forEach((el) => ro.observe(el));
  const onScroll = () => place(true);
  track.addEventListener("scroll", onScroll, { passive: true });
  window.addEventListener("resize", onScroll);
  // tab strips rewrite their buttons with innerHTML; put the pill back and follow the new active tab
  const mo = new MutationObserver(() => {
    pill = ensure();
    track.querySelectorAll(itemSel).forEach((el) => ro.observe(el));
    place(true);
  });
  mo.observe(track, { childList: true });
  place(true);
  return {
    place,
    destroy: () => {
      ro.disconnect();
      mo.disconnect();
      track.removeEventListener("scroll", onScroll);
      window.removeEventListener("resize", onScroll);
    },
  };
}

/** Hold a destructive button: fills over HOLD_MS, drains if released early, fires only when full. */
export function bindHold(btn: HTMLButtonElement, fire: () => void, hint: string) {
  btn.classList.add("hold");
  btn.setAttribute("aria-label", hint);
  if (!btn.querySelector(".hold-fill")) {
    const fill = document.createElement("i");
    fill.className = "hold-fill";
    fill.setAttribute("aria-hidden", "true");
    btn.prepend(fill);
  }
  if (!btn.querySelector(".hold-lab")) {
    const lab = document.createElement("span");
    lab.className = "hold-lab";
    while (btn.childNodes.length > 1) lab.appendChild(btn.childNodes[1]);
    btn.appendChild(lab);
  }
  let state: Hold = holdIdle();
  let raf = 0;
  let fired = false;
  const paint = (now: number) => {
    state = holdTick(state, now);
    const p = holdProgress(state, now);
    btn.style.setProperty("--hold", String(p));
    btn.classList.toggle("holding", state.phase === "holding");
    if (state.phase === "done" && !fired) {
      fired = true;
      fire();
      window.setTimeout(() => { fired = false; state = holdIdle(); btn.style.setProperty("--hold", "0"); btn.classList.remove("holding"); }, 240);
      return;
    }
    if (state.phase === "holding" || state.phase === "draining") raf = requestAnimationFrame(paint);
  };
  const start = (e: Event) => {
    e.preventDefault();
    if (fired) return;
    state = holdDown(state, performance.now());
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(paint);
  };
  const stop = () => {
    if (state.phase !== "holding") return;
    state = holdUp(state, performance.now());
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(paint);
  };
  btn.addEventListener("pointerdown", start);
  btn.addEventListener("pointerup", stop);
  btn.addEventListener("pointerleave", stop);
  btn.addEventListener("pointercancel", stop);
  btn.addEventListener("keydown", (e) => {
    if (e.key !== " " && e.key !== "Enter") return;
    if (e.repeat) return;
    start(e);
  });
  btn.addEventListener("keyup", (e) => {
    if (e.key !== " " && e.key !== "Enter") return;
    e.preventDefault();
    stop();
  });
  btn.addEventListener("click", (e) => { e.preventDefault(); e.stopPropagation(); });
  btn.addEventListener("blur", stop);
  void HOLD_MS; void HOLD_DRAIN_MS;
}

const TOOLTIP_SPACE_PATTERN = /\s+/g;
const TIP_SEL = "button[title], button[data-tip], .mini[title], .mini[data-tip], nav button, .sj, .look, .sw, .hk-keys, .chip, [data-tip]";

/** Warm-up tooltips for compact controls: first hover waits, neighbours follow at once. */
export function mountTips(root: ParentNode = document): () => void {
  let tip = document.querySelector<HTMLElement>(".warm-tip");
  if (!tip) {
    tip = document.createElement("div");
    tip.className = "warm-tip";
    tip.setAttribute("role", "tooltip");
    document.body.appendChild(tip);
  }
  tip.id = tip.id || `deskbud-tip-${crypto.randomUUID()}`;
  tip.hidden = true;
  let warmth: TipWarmth = { visible: false, leftAt: 0 };
  let timer = 0;
  let current: HTMLElement | null = null;

  const visibleOf = (element: HTMLElement): string => (element.innerText || element.textContent || "").replace(TOOLTIP_SPACE_PATTERN, " ").trim();
  const preserveName = (element: HTMLElement): void => {
    if (!element.matches("button, [role=button], a[href]")) return;
    if (visibleOf(element) || element.hasAttribute("aria-label") || element.hasAttribute("aria-labelledby")) return;
    const label = element.getAttribute("title") ?? element.dataset.tip;
    if (label) element.setAttribute("aria-label", label);
  };
  const textOf = (el: HTMLElement) =>
    (el.dataset.tip || el.getAttribute("title") || el.getAttribute("aria-label") || "").trim();
  /** it says no more than the label does; a label that's cut off still needs it */
  const repeats = (el: HTMLElement, text: string) => tipRestatesLabel(text, visibleOf(el)) && el.scrollWidth <= el.clientWidth + 1;
  const useful = (el: HTMLElement): string => {
    preserveName(el);
    const text = textOf(el);
    if (!text) return "";
    if (repeats(el, text)) {
      // the label is already on the control: drop the native title so the browser tip stays quiet too
      if (el.getAttribute("title") && repeats(el, el.getAttribute("title")!)) el.removeAttribute("title");
      if (el.dataset.tip && repeats(el, el.dataset.tip)) delete el.dataset.tip;
      return "";
    }
    return text;
  };

  const hide = () => {
    clearTimeout(timer);
    if (tip!.classList.contains("show")) warmth = tipLeave(performance.now());
    tip!.classList.remove("show");
    tip!.hidden = true;
    tip!.textContent = "";
    if (current) {
      const descriptions = (current.getAttribute("aria-describedby") ?? "").split(" ").filter((id: string): boolean => !!id && id !== tip!.id);
      if (descriptions.length) current.setAttribute("aria-describedby", descriptions.join(" "));
      else current.removeAttribute("aria-describedby");
    }
    current = null;
  };

  const show = (el: HTMLElement) => {
    const text = useful(el);
    if (!text) return;
    if (el.hasAttribute("title")) {
      el.dataset.tip = el.getAttribute("title")!;
      el.removeAttribute("title");
    }
    tip!.textContent = text;
    tip!.hidden = false;
    const name = el.getAttribute("aria-label") ?? visibleOf(el);
    if (!tipRestatesLabel(text, name)) {
      const descriptions = new Set((el.getAttribute("aria-describedby") ?? "").split(" ").filter(Boolean));
      descriptions.add(tip!.id);
      el.setAttribute("aria-describedby", [...descriptions].join(" "));
    }
    const r = el.getBoundingClientRect();
    tip!.classList.add("show");
    const tw = tip!.offsetWidth, th = tip!.offsetHeight;
    let x = r.left + r.width / 2 - tw / 2;
    let y = r.bottom + 6;
    x = Math.max(6, Math.min(x, innerWidth - tw - 6));
    if (y + th > innerHeight - 6) y = r.top - th - 6;
    tip!.style.left = `${Math.round(x)}px`;
    tip!.style.top = `${Math.round(y)}px`;
    warmth = tipShow();
    current = el;
  };

  const toward = (el: HTMLElement | null) => {
    if (el === current) return;
    const wait = tipWait(warmth, performance.now());
    hide();
    if (!el || !useful(el)) return;
    if (wait === 0) show(el);
    else timer = window.setTimeout(() => show(el), wait || TIP_FIRST_MS);
  };

  const pick = (t: EventTarget | null) => {
    const el = (t as HTMLElement | null)?.closest?.<HTMLElement>(TIP_SEL) ?? null;
    if (!el || el.closest(".warm-tip")) return null;
    if (!useful(el) && !el.getAttribute("title") && !el.dataset.tip) return null;
    if (!useful(el)) return null;
    return el;
  };

  const over = (e: Event) => toward(pick(e.target));
  const out = (e: Event) => {
    const next = pick((e as PointerEvent).relatedTarget);
    if (!next) hide();
  };
  root.addEventListener("pointerover", over);
  root.addEventListener("pointerout", out);
  const onFocusIn = (event: Event): void => {
    const element = pick(event.target);
    if (element && (event.target as HTMLElement).matches(":focus-visible")) toward(element);
  };
  const onFocusOut = (): void => hide();
  root.addEventListener("focusin", onFocusIn);
  root.addEventListener("focusout", onFocusOut);
  const prepareTitles = (): void => {
    root.querySelectorAll<HTMLElement>("[title]").forEach((element: HTMLElement): void => {
      preserveName(element);
      const title = element.getAttribute("title")!;
      if (repeats(element, title)) { element.removeAttribute("title"); return; }
      if (!element.dataset.tip) element.dataset.tip = title;
    });
  };
  prepareTitles();
  const mo = new MutationObserver(prepareTitles);
  mo.observe(root instanceof Document ? root.body : root as Node, { childList: true, subtree: true, attributes: true, attributeFilter: ["title"] });
  return (): void => {
    hide(); mo.disconnect();
    root.removeEventListener("pointerover", over);
    root.removeEventListener("pointerout", out);
    root.removeEventListener("focusin", onFocusIn);
    root.removeEventListener("focusout", onFocusOut);
  };
}
