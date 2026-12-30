// HTML overlay above the SVG: speech bubbles, right-click menu, focus ring, badge.
import { PRIO } from "./prio.ts";
import { invoke } from "@tauri-apps/api/core";
import type { Buddy, SayOpts } from "../buddy/buddy";
import { icon, iconize, iconizeWords } from "../shared/icons";
import { keysOf } from "../shared/hotkeys";
import { CX, HIP_Y, NECK, FACE, W, H } from "../buddy/rig";
import { HAND_PROPS } from "../buddy/props";
import { inSafeTriangle, pointInBox, type Box, type Pt, type SubSide } from "../shared/micro";
import { durationInRange, parseDuration, scrollFade } from "../shared/polish";
import { answerDigit, balloonPath, FOLD_MS, formOf, GLIDE_MS, glideInset, inView, moreLabel, readMs, tabLabel, tuckMs, type Rect, type Tail } from "../shared/bubble";
import { still } from "../shared/stillness";

const esc = (t: string) => t.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

interface Queued { text: string; opts: SayOpts; at: number; /** it had folded to its tab, and comes back as one */ tucked?: boolean; }

export { PRIO };
const STALE = 20 * 60_000; // a bubble that waited this long is out of date: dropped

/** A quick button beside his head. `on` set = a switch (filled when on); `alert` = red; `badge` = a count. */
export interface Chip { icon: string; label: string; fn: () => void; on?: boolean; alert?: boolean; badge?: string; alt?: () => void;
  /** the short label shown on hover (default: `label`, which screen readers get in full) */
  tip?: string;
  /** 0–100: a ring around the button fills up (null: a ring that spins, no number yet) */
  progress?: number | null }

export class Overlay {
  bubble: HTMLDivElement;
  private bubbleText: HTMLDivElement;
  private bubbleBtns: HTMLDivElement;
  private bubbleX: HTMLButtonElement;
  /** a slip's surface, apart from the words: it can glide to a new size while they're already in place */
  private bubbleBack: HTMLDivElement;
  /** a remark's: the ink balloon, drawn to its size (drawInk) */
  private ink: SVGSVGElement;
  /** the buttons behind "···", under the first line */
  private bubbleRest: HTMLDivElement;
  private bubbleTab: HTMLButtonElement;
  /** he says it (a balloon, nothing to click) or he holds it (a slip) */
  private form: "talk" | "slip" = "talk";
  /** which side of his head it's on: 1 right, −1 left, 0 above him (no room beside him) */
  side: -1 | 0 | 1 = 1;
  private tucked = false;
  private tuckTimer = 0;
  /** its height when it opened: "···" opens downward from there, so what you were reading stays put */
  private openH = 0;
  private bubbleMore: HTMLDivElement;
  menu: HTMLDivElement;
  private findBox: HTMLDivElement;
  private find: HTMLInputElement;
  private findList: HTMLDivElement;
  ring: HTMLDivElement;
  private ringArc: SVGCircleElement;
  private ringText: HTMLDivElement;
  badge: HTMLDivElement;
  private hideTimer = 0;
  private stayTimer = 0;
  /** when a timed bubble is due to close, and whether the pointer is on it (the clock waits meanwhile) */
  private hideAt = 0;
  /** what was left on the clock when it stopped */
  private hideLeft = 0;
  private hovering = false;
  /** where his head was when a bubble with buttons opened: it stays there while he dances or hops */
  private hold = { x: 0, y: 0, lift: 0 };
  /** how far above his head it has to be, for what he's holding up */
  private liftNow() {
    const p = this.b.pose;
    return Math.max(HAND_PROPS[p.propR]?.lift ?? 0, HAND_PROPS[p.propL]?.lift ?? 0);
  }
  private queue: Queued[] = [];
  private sticky = false;
  private pos = { x: -1, y: -1 };
  /** where it hangs: his head, but not every bob of it (follow) */
  private at = { x: 0, y: 0, moving: false, t: 0 };
  private bh = 0;
  menuOpen = false;
  private sub!: HTMLDivElement;
  private subFor: HTMLElement | null = null;
  private subFrom: Pt = { x: 0, y: 0 };
  private subSide: SubSide = "right";
  private subHold = false;
  private subActs: MenuAct[] = [];
  currentKey = "";   // suggestion key of the visible bubble ("" = you asked for it)
  /** what's on screen now, so it can come back if something more important takes its place */
  private current: Queued | null = null;
  /** other clickable bits beside the buddy (e.g. the shelf's box); counted while they have class "show" */
  hitExtras: HTMLElement[] = [];

  constructor(private host: HTMLElement, private b: Buddy) {
    this.bubble = div("bubble");
    this.bubbleBack = div("bubble-back", this.bubble);
    // behind it: the edges of the ones waiting their turn, and how many
    div("bubble-under two", this.bubbleBack);
    div("bubble-under", this.bubbleBack);
    div("bubble-face", this.bubbleBack);
    this.bubbleMore = div("bubble-more", this.bubbleBack);
    this.ink = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    this.ink.setAttribute("class", "bubble-ink");
    this.ink.setAttribute("aria-hidden", "true");
    this.bubble.appendChild(this.ink);
    this.bubbleText = div("bubble-text", this.bubble);
    this.bubbleBtns = div("bubble-btns", this.bubble);
    this.bubbleRest = div("bubble-rest", this.bubble);
    this.bubbleTab = btn("bubble-tab", this.bubble, "") as HTMLButtonElement;
    this.bubbleTab.type = "button";
    this.bubbleTab.addEventListener("click", (e) => { e.stopPropagation(); this.untuck(); });
    this.bubbleText.id = "bubble-text";
    // the way out, on every slip (a remark goes by itself). It only closes it: it's no answer, and stops nothing.
    this.bubbleX = document.createElement("button");
    this.bubbleX.className = "bubble-x";
    this.bubbleX.type = "button";
    this.bubbleX.setAttribute("aria-label", "Close");
    this.bubbleX.innerHTML = icon("x");
    this.bubbleX.addEventListener("click", (e) => { e.stopPropagation(); this.closeBubble(); });
    this.bubble.appendChild(this.bubbleX);
    this.bubble.tabIndex = -1;
    this.bubble.setAttribute("role", "dialog");
    this.bubble.setAttribute("aria-label", "Deskbud says");
    this.bubble.setAttribute("aria-describedby", "bubble-text");
    host.appendChild(this.bubble);
    // what he says, for screen readers; the hotkey (keysOf("answer")) brings the keyboard to it
    this.live = div("sr-only", document.body);
    this.live.setAttribute("role", "status");
    this.bubble.addEventListener("keydown", (e) => this.bubbleKey(e));
    window.addEventListener("blur", () => this.bubbleLeft());
    // a timed bubble doesn't close while you're on it (reading the updates list, dragging a slider)
    this.bubble.addEventListener("pointerenter", () => {
      // and it doesn't move from under the mouse on its way to the ×
      if (!this.sticky || this.tucked) { this.hold = { x: this.at.x, y: this.at.y, lift: this.liftNow() }; this.b.stayPut(true); }
      this.hovering = true;
      this.pauseHide();
    });
    this.bubble.addEventListener("pointerleave", () => {
      this.hovering = false;
      if (!this.sticky || this.tucked) { this.at = { ...this.at, x: this.hold.x, y: this.hold.y }; this.b.stayPut(false); }
      this.resumeHide();
    });

    this.menu = div("menu");
    host.appendChild(this.menu);
    this.sub = div("menu-sub");
    this.sub.setAttribute("role", "menu");
    this.sub.setAttribute("aria-label", "More");
    host.appendChild(this.sub);
    this.sub.addEventListener("pointerenter", () => { this.subHold = true; });
    this.sub.addEventListener("pointerleave", () => { this.subHold = false; });
    this.sub.addEventListener("keydown", (e) => this.subKey(e));
    document.addEventListener("pointermove", (e) => this.guardSub(e));
    // hover text for the compact list rows: its own element, because the menu scrolls (and would clip it)
    this.tip = div("mtip");
    this.tip.setAttribute("role", "tooltip");
    host.appendChild(this.tip);
    this.menu.addEventListener("pointerover", (e) => this.tipToward((e.target as Element).closest<HTMLElement>("[data-tip]")));
    this.menu.addEventListener("pointerleave", () => this.hideTip());
    // keyboard focus shows the same hint (only when it came from the keyboard)
    this.menu.addEventListener("focusin", (e) => {
      const el = e.target as HTMLElement;
      if (el.matches(":focus-visible")) this.tipToward(el.closest<HTMLElement>("[data-tip]"));
    });
    this.menu.addEventListener("keydown", (e) => this.menuKey(e));
    // one box for the menu's whole life: drawing the menu again never loses what you're typing
    this.findBox = div("mfind");
    this.findBox.innerHTML = `${icon("search")}<input type="text" role="combobox" aria-autocomplete="list" aria-controls="mfound" autocomplete="off" spellcheck="false" maxlength="600">`;
    this.find = this.findBox.querySelector("input")!;
    this.findBox.addEventListener("click", (e) => { e.stopPropagation(); this.find.focus(); });
    this.find.addEventListener("input", () => this.findTyped());
    this.find.addEventListener("keydown", (e) => this.findKey(e));
    this.findList = div("mfound");
    this.findList.id = "mfound";
    this.findList.setAttribute("role", "listbox");
    this.findList.setAttribute("aria-label", "What fits");
    this.findList.addEventListener("scroll", () => this.paintFade(this.findList));
    // (pressing a row mustn't take the keyboard out of the box)
    this.findList.addEventListener("pointerdown", (e) => e.preventDefault());
    // ways out: Esc, a click anywhere in the window that isn't the menu, or clicking another app
    document.addEventListener("keydown", (e) => { if (e.key === "Escape" && this.menuOpen) this.closeMenu(); });
    window.addEventListener("blur", () => { if (this.menuOpen && this.menuFocused) this.closeMenu(false); });
    document.addEventListener("pointerdown", (e) => {
      if (this.menuOpen && !this.menu.contains(e.target as Node) && !this.sub.contains(e.target as Node)) this.closeMenu();
    }, true);

    this.ring = div("ring");
    this.ring.innerHTML = `<svg viewBox="0 0 44 44"><circle cx="22" cy="22" r="18" class="ring-bg"/><circle cx="22" cy="22" r="18" class="ring-fg"/></svg>`;
    this.ringArc = this.ring.querySelector(".ring-fg")!;
    this.ringText = div("ring-text", this.ring);
    host.appendChild(this.ring);
    this.ring.setAttribute("role", "button");
    this.ring.title = "Focus timer: click for pause, +5 min and more";
    this.ring.addEventListener("pointerdown", (e) => e.stopPropagation());
    this.ring.addEventListener("click", (e) => { e.stopPropagation(); this.onRing?.(); });
    this.hitExtras.push(this.ring);

    this.badge = div("badge");
    this.badge.title = "Keeping Teams green";
    host.appendChild(this.badge);

  }


  // ------------------------------------------------------------------ quick toggles beside his head
  // A round button that appears only while it's useful (e.g. "sing along" while a song plays) and
  // flips its feature with one click, so you needn't go to Settings for it. Stacked left of his head.

  private chipBox: HTMLDivElement | null = null;
  private chipEls = new Map<string, HTMLButtonElement>();
  private chipFns = new Map<string, Chip>();
  private chipSig = new Map<string, string>();

  /** Show (or update) the chip `id`, or take it away with null. Cheap to call every tick.
   *  Chips stack in the order they were first shown. */
  setChip(id: string, c: Chip | null) {
    let el = this.chipEls.get(id);
    if (!c) { el?.classList.remove("show"); return; }
    if (!this.chipBox) { this.chipBox = div("chips"); this.host.appendChild(this.chipBox); this.pos = { x: -1, y: -1 }; }
    if (!el) {
      el = document.createElement("button");
      el.className = "chip";
      el.addEventListener("click", (e) => { e.stopPropagation(); this.chipFns.get(id)?.fn(); });
      el.addEventListener("pointerdown", (e) => e.stopPropagation()); // not a drag or a pet
      // its label slides out beside it (the system tooltip doesn't show in this see-through window):
      // on his far side, or toward him when that side has no room
      const tipSide = () => {
        const tip = el!.querySelector<HTMLElement>(".chip-tip");
        if (tip) el!.classList.toggle("tip-right", !!this.chipBox?.classList.contains("flip") || el!.getBoundingClientRect().left < tip.getBoundingClientRect().width + 12);
      };
      el.addEventListener("pointerenter", tipSide);
      el.addEventListener("focus", tipSide);
      el.addEventListener("contextmenu", (e) => {
        e.stopPropagation(); e.preventDefault();
        const ch = this.chipFns.get(id);
        (ch?.alt ?? ch?.fn)?.();
      });
      this.chipBox.appendChild(el);
      this.chipEls.set(id, el);
      this.hitExtras.push(el);
    }
    this.chipFns.set(id, c);
    const sig = `${c.icon}|${c.on}|${c.label}|${c.tip}|${c.badge ?? ""}|${c.alert ?? ""}|${c.progress}`;
    if (this.chipSig.get(id) !== sig) {
      this.chipSig.set(id, sig);
      const ring = c.progress === undefined ? ""
        : `<svg class="chip-ring${c.progress === null ? " spin" : ""}" viewBox="0 0 40 40" aria-hidden="true"><circle cx="20" cy="20" r="18" pathLength="100" stroke-dasharray="${c.progress ?? 30} 100"/></svg>`;
      el.innerHTML = icon(c.icon) + ring + (c.badge ? `<b class="chip-n">${c.badge}</b>` : "") + `<span class="chip-tip" aria-hidden="true">${esc(c.tip ?? c.label)}</span>`;
      el.classList.toggle("on", !!c.on);
      el.classList.toggle("alert", !!c.alert);
      el.setAttribute("aria-label", c.label);
      if (c.on !== undefined) el.setAttribute("aria-pressed", String(c.on)); else el.removeAttribute("aria-pressed");
    }
    el.classList.add("show");
  }

  private chipAt = "";
  /** The buttons hold still where he stands (his box), not on his animated head: he bobs and jumps
   *  to music, and a button that moves with him is one you can't hit. Full size whatever his size
   *  (like the menu), right edge just clear of his hair. */
  private placeChips() {
    if (!this.chipBox) return;
    const z = this.uiZoom();
    let top = HIP_Y + NECK + FACE - 128 + 30; // his resting head height
    // left of his head; at the left edge of the screen, where they'd be off it, on his other side
    const flip = CX - Overlay.BODY_HALF - 6 - Overlay.CHIP * z < this.visibleArea().x0 && this.winWide();
    const right = Math.max(CX - Overlay.BODY_HALF - 6, 2 + Overlay.CHIP * z);
    if (flip) top += 60; // under the focus ring and the agents pill
    // a bubble on their side has the place beside his head: they wait under it, or step back if there's no room there
    const box = this.bubbleBox(), under = !!box && (!this.side || this.side === (flip ? 1 : -1));
    if (under) top = Math.max(top, box!.y1 + (this.form === "talk" ? 38 : 10)); // (clear of a balloon's tail)
    this.chipBox.classList.toggle("no-room", under && top + Overlay.CHIP * z > HIP_Y + 40);
    const at = flip ? `translate(${CX + Overlay.BODY_HALF + 8}px, ${Math.round(top)}px) scale(${z})`
      : `translate(${Math.round(right)}px, ${Math.round(top)}px) scale(${z}) translateX(-100%)`;
    if (at !== this.chipAt) { this.chipAt = at; this.chipBox.style.transform = at; this.chipBox.classList.toggle("flip", flip); }
  }

  /** Clicks on the focus ring (it takes clicks while it shows). */
  onRing: (() => void) | null = null;

  /** the screen area around him (rig px) when the bubble opened: how high it may reach */
  private vis = { x0: 4, y0: 4, x1: W - 4, y1: H - 4 };
  private bw = 0;
  private bz = 1;

  // ------------------------------------------------------------------ his bubble, from the keyboard

  private live: HTMLDivElement;
  private liveTimer = 0;
  /** the bubble has the keyboard (it gives it back when it closes, or on Esc) */
  private hasKeys = false;
  private get bubbleKeys() { return this.hasKeys; }
  private set bubbleKeys(on: boolean) {
    if (on === this.hasKeys) return;
    this.hasKeys = on;
    // the numbers on the choices show only while they work
    if (on && this.tucked) this.untuck();
    const from = on && this.bubbleVisible && this.bubbleBtns.querySelector("[data-num]") ? this.backRect() : null;
    this.bubble.classList.toggle("keys", on);
    if (from) { this.measure(); this.place(); this.glide(from, false); }
  }
  private lastSaid: Queued | null = null;

  /** Take the keyboard from the app you're in, like the menu does; false if Windows says no. */
  takeKeys = () => invoke<boolean>("menu_focus", { take: true }).then((ok) => !!ok, () => false);
  giveKeys = () => { (document.activeElement as HTMLElement | null)?.blur?.(); void invoke("menu_focus", { take: false }).catch(() => {}); };

  private announce(opts: SayOpts) {
    clearTimeout(this.liveTimer);
    if (opts.key === "♪") return; // a song's words, line after line
    const labels = [...this.bubble.querySelectorAll(".bubble-btns button:not(.bubble-dots), .bubble-rest button")].map((b) => (b.querySelector("kbd") ? b.textContent?.replace(/^\s*\d/, "") : b.textContent)?.trim()).filter(Boolean);
    const said = this.bubbleText.innerText.trim();
    const more = this.waiting ? ` ${this.waiting} more waiting.` : "";
    this.tell(`${said}${labels.length ? `${/[.!?…]$/.test(said) ? "" : "."} ${labels.join(", ")}. ${keysOf("answer")} to answer.` : ""}${more}`);
  }

  /** For screen readers only: something he shows you without a word (a break, the internet gone). */
  tell(text: string) {
    clearTimeout(this.liveTimer);
    this.live.textContent = "";
    this.liveTimer = window.setTimeout(() => { this.live.textContent = text; }, 60); // the same words twice are read twice
  }

  /** What you asked for is done, and there's nothing to read about it: he nods with a thumbs-up. In words only
   *  when you couldn't see him do it. */
  done(words: string) {
    if (this.b.sprite.active || this.b.hidden || this.b.held || this.b.priority > 2) { this.say(words); return; }
    this.tell(`${words}.`);
    void this.b.play("gotIt", undefined, { force: true });
  }

  /** The hotkey: the keyboard goes to the bubble on screen, or to the last thing he said (shown again). */
  async readBubble() {
    if (!this.bubbleVisible) {
      const last = this.lastSaid;
      if (last && Date.now() - last.at < 10 * 60_000) this.show({ ...last, opts: { ...last.opts, ms: 15_000 } });
      else this.say("Nothing needs you right now 👋", { ms: 6000 });
    }
    const ok = await this.takeKeys();
    if (!ok) return;
    if (!this.bubbleVisible) { this.giveKeys(); return; }
    this.bubbleKeys = true;
    this.pauseHide(); // no clock while you're reading
    this.bubble.focus({ preventScroll: true });
  }

  /** The window lost the keyboard: a bubble without buttons goes a little later, as after a hover. */
  private bubbleLeft() {
    if (!this.bubbleKeys) return;
    this.bubbleKeys = false;
    this.hideLeft = Math.max(4000, this.hideLeft);
    this.resumeHide();
  }

  private bubbleKey(e: KeyboardEvent) {
    if (!this.bubbleKeys) return;
    if (e.key === "Escape") {
      e.preventDefault();
      if (!this.sticky) { this.closeBubble(); return; } // (a question stays up: Esc isn't an answer)
      this.bubbleKeys = false;
      this.giveKeys();
    } else if (answerDigit(e) && !(e.target as HTMLElement).closest("input, textarea, select")) {
      const pick = this.bubbleBtns.querySelector<HTMLButtonElement>(`[data-num="${answerDigit(e)}"]`);
      if (pick) { e.preventDefault(); pick.click(); }
    } else if (e.key === "Tab") {
      const all = [...this.bubble.querySelectorAll<HTMLElement>("button, input, select, a[href], [tabindex='0']")].filter((x) => x.offsetParent);
      if (!all.length) { e.preventDefault(); return; }
      const i = all.indexOf(document.activeElement as HTMLElement);
      e.preventDefault();
      all[e.shiftKey ? (i <= 0 ? all.length - 1 : i - 1) : (i + 1) % all.length].focus();
    }
  }

  /** counts bubbles shown, so a caller can tell whether its bubble was replaced */
  sayCount = 0;

  /** Show a speech bubble. Important messages (with buttons) aren't replaced by chatter. */
  say = (text: string, opts: SayOpts = {}) => {
    const entry: Queued = { text, opts, at: Date.now() };
    const prio = (o: SayOpts) => o.prio ?? PRIO.normal;
    if (this.sticky && this.bubbleVisible && this.current) {
      const cur = this.current.opts;
      const sameKey = !!opts.key && opts.key === cur.key;
      // chatter never covers buttons; it waits (a few at most, they go stale anyway)
      if (!opts.buttons?.length && !sameKey && !opts.over) {
        if (this.queue.filter((q) => !q.opts.buttons?.length).length < 3) this.enqueue(entry);
        return;
      }
      // the same bubble again (an update to it) replaces itself; something that matters less waits
      if (!sameKey && prio(opts) < prio(cur)) { this.enqueue(entry); return; }
      // something that matters as much or more: this one steps aside and comes back after
      if (!sameKey && !cur.once) this.enqueue({ ...this.current, tucked: this.tucked }, true);
    }
    this.show(entry);
  };

  /** Put a bubble in line: highest priority first, then oldest. `front` puts it ahead of its equals. */
  private enqueue(q: Queued, front = false) {
    const p = q.opts.prio ?? PRIO.normal;
    this.queue = this.queue.filter((x) => !(q.opts.key && x.opts.key === q.opts.key));
    let i = this.queue.findIndex((x) => (x.opts.prio ?? PRIO.normal) < p || (front && (x.opts.prio ?? PRIO.normal) === p));
    if (i < 0) i = this.queue.length;
    this.queue.splice(i, 0, q);
    if (this.queue.length > 8) this.queue.length = 8;
    this.showWaiting();
  }

  /** requests that wait elsewhere for this screen (the inbox says one at a time) */
  moreWaiting: () => number = () => 0;
  private waiting = 0;

  /** Behind a bubble with buttons: the edges of the others that want an answer, and how many. */
  showWaiting() {
    if (!this.bubbleVisible) return; // it leaves as it was
    const now = Date.now();
    const n = this.sticky || this.tucked ? this.queue.filter((q) => q.opts.buttons?.length && now - q.at < STALE).length + Math.max(0, this.moreWaiting()) : 0;
    if (n === this.waiting) return;
    this.waiting = n;
    this.bubble.dataset.waiting = String(Math.min(2, n));
    if (n) this.bubbleMore.textContent = moreLabel(n); // (the number stays while it fades out)
    if (this.tucked) this.paintTab();
  }

  // ---- from one size to the next. The words are in place at once; only the surface behind them travels.

  private backRect(): Rect { return this.bubbleBack.getBoundingClientRect(); }

  /** its size on screen, for keeping it there */
  private measure() {
    this.vis = this.visibleArea();
    this.bubble.style.setProperty("--room", `${Math.floor(this.vis.x1 - this.vis.x0 - 8)}px`);
    const z = this.fitZoom(this.bubble.offsetWidth, this.bubble.offsetHeight, this.vis);
    this.bubble.style.setProperty("--mz", String(z));
    this.bh = this.bubble.offsetHeight * z;
    this.bw = this.bubble.offsetWidth * z;
    this.bz = z;
    this.pos = { x: -1, y: -1 };
  }

  private glide(from: Rect, words: boolean) {
    this.stopGlide();
    if (still() || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const to = this.backRect(), scale = (to.right - to.left) / Math.max(1, this.bubbleBack.offsetWidth);
    if (Math.abs(from.left - to.left) + Math.abs(from.right - to.right) + Math.abs(from.top - to.top) < 2) return;
    const o = { duration: GLIDE_MS, easing: "cubic-bezier(.22,1,.36,1)" };
    this.glides = [this.bubbleBack.animate([{ inset: glideInset(from, to, scale) }, { inset: "-1px" }], o)];
    // new words come in once the surface has nearly reached them (a percentage ticking up just changes)
    if (words || Math.abs((from.bottom - from.top) - (to.bottom - to.top)) > 8 * scale)
      for (const el of [this.bubbleText, this.bubbleBtns, this.bubbleRest])
        this.glides.push(el.animate([{ opacity: 0 }, { opacity: 0, offset: .25 }, {}], { duration: 200, easing: "linear" }));
  }
  /** It comes from him: a balloon out of his mouth, a slip out of his hand. */
  private pop() {
    if (still() || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const { x, y } = this.pos, z = this.bz, talk = this.form === "talk";
    const ox = this.side > 0 ? 0 : this.side ? this.bw : this.bw / 2, oy = talk || !this.side ? this.bh : this.bh / 2;
    const small = (k: number) => `translate(${(x + ox * (1 - k)).toFixed(1)}px, ${(y + oy * (1 - k)).toFixed(1)}px) scale(${z * k})`;
    this.glides.push(this.bubble.animate(
      [{ transform: small(talk ? 0.82 : 0.93), opacity: 0 }, { opacity: 1, offset: 0.4 }, { transform: small(1) }],
      { duration: talk ? 210 : 170, easing: talk ? "cubic-bezier(.3,1.35,.55,1)" : "cubic-bezier(.22,1,.36,1)" }));
  }
  private glides: Animation[] = [];
  private stopGlide() { for (const a of this.glides) a.cancel(); this.glides = []; cancelAnimationFrame(this.inkTween); }

  // ---- the balloon

  private inkTween = 0;
  private tail: Tail | null = null;

  /** Draw the balloon round the words (its own px). `w`, `h`: another size, on the way to its own. */
  private drawInk(w = this.bubble.offsetWidth, h = this.bubble.offsetHeight) {
    const W0 = this.bubble.offsetWidth, H0 = this.bubble.offsetHeight, thought = this.bubble.classList.contains("thought");
    // the corner by his mouth keeps its place, whatever the size
    const dx = this.side < 0 ? W0 - w : this.side ? 0 : (W0 - w) / 2, dy = H0 - h, t = this.tail;
    const base = t && Math.min(Math.max(t.base - dx, 24), w - 24);
    const tail = t && !thought ? { ...t, base: base!, x: t.x - dx, y: t.y - dy } : null;
    const layer = (cls: string, grow: number, sway: number) => {
      const dots = t && thought ? [[0.3, 5.5], [0.8, 3]].map(([k, r]) =>
        `<circle cx="${(base! + (t.x - dx - base!) * k).toFixed(1)}" cy="${(h + 8 + (t.y - dy - h - 8) * k).toFixed(1)}" r="${r + grow}"/>`).join("") : "";
      return `<g class="${cls}"><path d="${balloonPath(w, h, tail, grow, sway)}"/>${dots}</g>`;
    };
    this.ink.innerHTML = `<g transform="translate(${dx.toFixed(1)} ${dy.toFixed(1)})">${layer("ink-halo", 4.8, 1)}${layer("ink-line", 2.8, 1)}${layer("ink-paper", 0, -1)}</g>`;
  }

  /** One remark after another: the balloon stretches to the new words instead of jumping. */
  private stretchInk(from: { w: number; h: number }) {
    if (still() || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const w = this.bubble.offsetWidth, h = this.bubble.offsetHeight, t0 = performance.now();
    if (Math.abs(from.w - w) + Math.abs(from.h - h) < 3) return;
    this.glides.push(this.bubbleText.animate([{ opacity: 0 }, { opacity: 0, offset: .3 }, {}], { duration: 190, easing: "linear" }));
    const step = () => {
      const k = Math.min(1, (performance.now() - t0) / 190), e = 1 - (1 - k) ** 3;
      this.drawInk(from.w + (w - from.w) * e, from.h + (h - from.h) * e);
      if (k < 1) this.inkTween = requestAnimationFrame(step);
    };
    step();
  }

  // ---- "···" and the tab

  /** The rest of what it offers, under the first line, which doesn't move. */
  private toggleRest(open = !this.bubble.classList.contains("open")) {
    if (open === this.bubble.classList.contains("open")) return;
    const from = this.backRect();
    this.bubble.classList.toggle("open", open);
    this.bubbleBtns.querySelector(".bubble-dots")?.setAttribute("aria-expanded", String(open));
    this.measure();
    this.place();
    this.glide(from, false);
  }

  /** Not answered for a while: it folds to a small tab that says who's waiting. A click (or the hotkey) opens it. */
  private tuck() {
    const el = document.activeElement;
    if (!this.bubbleVisible || this.tucked) return;
    if (this.hovering || this.bubbleKeys || this.menuOpen || (el instanceof HTMLInputElement && this.bubble.contains(el))) { this.armTuck(4000); return; }
    const from = this.backRect();
    this.setTuck(true);
    this.glide(from, false);
  }
  private untuck() {
    if (!this.tucked) return;
    const from = this.backRect();
    this.setTuck(false);
    this.glide(from, false);
    this.armTuck(tuckMs(this.bubbleText.innerText.length));
  }
  private setTuck(on: boolean) {
    clearTimeout(this.tuckTimer);
    this.tucked = on;
    this.bubble.classList.toggle("tuck", on);
    if (on) { this.bubble.classList.remove("open"); this.paintTab(); this.at = { ...this.at, x: this.hold.x, y: this.hold.y }; }
    else this.hold = { x: this.at.x, y: Math.max(0, this.at.y), lift: this.liftNow() };
    this.b.stayPut(!on && this.sticky);
    this.measure();
    this.openH = this.bh;
    this.place();
  }
  private paintTab() {
    const label = this.current?.opts.tab ?? tabLabel(this.bubbleText.innerText);
    this.bubbleTab.innerHTML = `<i aria-hidden="true"></i><span>${esc(label)}</span>${this.waiting ? `<small>+${this.waiting}</small>` : ""}`;
    this.bubbleTab.setAttribute("aria-label", `${label}. Open it`);
  }
  private armTuck(ms: number) {
    clearTimeout(this.tuckTimer);
    this.tuckTimer = window.setTimeout(() => this.tuck(), ms);
  }

  /** "Don't show these" is offered for kinds he brings up himself (voice.ts). */
  canMute: (key: string) => boolean = () => false;
  onMute: (key: string) => void = () => {};
  /** you pressed one of its buttons: worth saying */
  onUse: (key: string) => void = () => {};

  /** where the bubble you just answered was, for what takes its place at once */
  private left: { key: string; rect: Rect; at: number } | null = null;

  /** The bubble you just answered folds into one line that says what you did, then goes. */
  fold(sign: "check" | "x", text: string, ms = FOLD_MS) {
    if (this.bubbleVisible || this.menuOpen) return; // something newer is up
    clearTimeout(this.nextTimer); // what's waiting comes after it
    this.show({ text: `${icon(sign, "i ie")} ${esc(text)}`, opts: { ms, fold: true, html: true }, at: Date.now() });
  }
  private nextTimer = 0;

  /** Take a bubble back, wherever it is: on screen (hidden) or waiting in line (removed). */
  drop(key: string) {
    this.queue = this.queue.filter((q) => q.opts.key !== key);
    if (this.bubbleVisible && this.currentKey === key) this.hideBubble();
    else this.showWaiting();
  }

  private show({ text, opts, at, tucked }: Queued) {
    const before = this.bubbleVisible ? this.current : null;
    // one slip after another glides to its new size, and one balloon after another stretches; only a change
    // from one to the other is a new thing arriving
    const was = this.left, same = !!opts.key && opts.key !== "♪", formWas = this.form;
    const wasSize = { w: this.bubble.offsetWidth, h: this.bubble.offsetHeight };
    let from = this.menuOpen ? null
      : before ? this.backRect()
      : was && Date.now() - was.at < (opts.fold ? 400 : 60) && (opts.fold || same && was.key === opts.key) ? was.rect : null;
    this.left = null;
    clearTimeout(this.tuckTimer);
    this.tucked = false;
    this.bubble.classList.remove("open", "tuck", "shy");
    this.stopGlide();
    this.current = { text, opts, at };
    before?.opts.onHide?.();
    this.sayCount++;
    this.shownAt = Date.now();
    clearTimeout(this.hideTimer);
    this.currentKey = opts.key ?? "";
    this.bubble.classList.toggle("thought", !!opts.thought);
    this.bubble.classList.toggle("fold", !!opts.fold);
    if (opts.html) { this.bubbleText.innerHTML = text; iconizeWords(this.bubbleText); }
    else this.bubbleText.innerHTML = iconize(text).replace(/\n/g, "<br>");
    this.bubbleBtns.innerHTML = this.bubbleRest.innerHTML = "";
    this.sticky = !!opts.buttons?.length;
    const said = (this.bubbleText.textContent ?? "").trim();
    const rich = !!this.bubbleText.querySelector("small, div, ol, ul, table, form, input, code, button, a, img");
    this.form = opts.thought || opts.key === "♪" ? "talk" : formOf({ buttons: opts.buttons?.length ?? 0, rich, chars: said.length, fold: opts.fold });
    if (formWas !== this.form) from = null;
    this.bubble.classList.toggle("talk", this.form === "talk");
    this.bubble.classList.toggle("wide", this.form === "talk" && said.length > 64);
    const acts = (opts.buttons ?? []).filter((x) => x.fn || (x.primary && opts.buttons!.length === 1));
    // buttons to click: he stays where he is so they don't walk off (at most a minute: one left
    // unanswered for hours shouldn't keep him rooted to the spot)
    clearTimeout(this.stayTimer);
    this.b.stayPut(this.sticky);
    if (this.sticky) this.stayTimer = window.setTimeout(() => this.b.stayPut(false), 60_000);
    // the buttons hold still where his head is now (not mid-hop), not on his swaying, bobbing head
    this.hold = { x: this.b.pose.x, y: Math.max(0, this.b.pose.y), lift: this.liftNow() };
    if (!before) this.at = { x: this.hold.x, y: this.hold.y, moving: false, t: 0 };
    const seen = inView(acts, said);
    // the one that matters most comes first, whatever order they were given in
    const order = [...acts.keys()].sort((a, b) => Number(!seen.includes(a)) - Number(!seen.includes(b)));
    for (const i of order) {
      const btn = acts[i];
      const e = document.createElement("button");
      e.innerHTML = iconize(btn.label);
      // (Allow and Deny look the same: allowing should be a choice you read, not a reflex)
      if (btn.primary || (seen.length === 1 && seen[0] === i && !btn.answer)) e.className = "primary";
      if (btn.answer) {
        e.classList.add(`ans-${btn.answer}`);
        e.insertAdjacentHTML("afterbegin", icon(btn.answer === "yes" ? "check" : "x"));
      }
      if (btn.num) {
        e.dataset.num = String(btn.num);
        e.setAttribute("aria-keyshortcuts", String(btn.num));
        e.insertAdjacentHTML("afterbegin", `<kbd>${btn.num}</kbd>`);
      }
      e.onclick = (ev) => {
        ev.stopPropagation();
        // a double click's second half isn't an answer to what just came up under it
        if (ev.detail > 1 && Date.now() - this.shownAt < 500) return;
        const keys = this.bubbleKeys;
        this.bubbleKeys = false;
        if (opts.key) this.onUse(opts.key);
        this.hideBubble();
        btn.fn?.();
        if (!keys) return;
        // his next question is up already: stay with it
        if (this.bubbleVisible && this.sticky) { this.bubbleKeys = true; this.bubble.focus({ preventScroll: true }); }
        // ("Answer" opened the menu to type in: the keyboard is the menu's now)
        else if (!this.menuOpen) this.giveKeys();
      };
      (seen.includes(i) ? this.bubbleBtns : this.bubbleRest).appendChild(e);
    }
    if (opts.key && this.sticky && this.canMute(opts.key)) {
      const key = opts.key;
      btn("quiet", this.bubbleRest, "Don't show these").onclick = (ev) => { ev.stopPropagation(); this.hideBubble(); this.onMute(key); };
    }
    const more = this.bubbleRest.childElementCount > 0;
    if (more) {
      const dots = btn("bubble-dots", this.bubbleBtns, "<span aria-hidden=\"true\">···</span>");
      dots.setAttribute("aria-label", "More");
      dots.setAttribute("aria-expanded", "false");
      dots.onclick = (ev) => { ev.stopPropagation(); this.toggleRest(); };
    }
    this.bubble.classList.toggle("has-more", more);
    this.bubble.classList.toggle("cells", acts.some((x) => x.answer));
    this.bubble.classList.toggle("choices", acts.some((x) => x.num));
    // one short line and one button: all on one line
    this.bubble.classList.toggle("row", this.form === "slip" && !rich && !opts.fold && seen.length < 2 && said.length <= 30);
    // full size whatever his size, like the menu (buttons stay ≥ 24 px, text stays readable), as long
    // as it still fits on screen above him (a tall list in a window that's only his own box)
    this.bubble.classList.add("show");
    opts.onShow?.(this.bubble);
    this.measure();
    this.openH = this.bh;
    this.pickSide(!!from);
    this.showWaiting();
    if (this.form === "talk") { if (!opts.thought) this.b.talk?.(text); }
    // a slip he brings you: a hand to it, a look at you (not over something he's already acting out)
    else if (!opts.fold && !before && opts.prio !== PRIO.you && this.b.priority < 2 && !this.b.dragging && this.b.actionName !== "sleep" && !still())
      void this.b.play("present", { side: () => this.side });
    this.place();
    if (this.form === "talk") { this.drawInk(); if (from) this.stretchInk(wasSize); }
    else if (from) this.glide(from, !before);
    if (!from) this.pop();
    // a remark stays as long as it takes to read, whoever says it. A slip never less than that
    const chars = said.length, read = readMs(chars);
    const ms = opts.fold || opts.key === "♪" ? opts.ms! : this.form === "talk" ? (opts.ms === 0 || (opts.ms ?? 0) >= 10_000 ? opts.ms! : read) // (0, or a long one: he's still at it)
      : opts.ms ? Math.max(opts.ms, read + (this.sticky ? 3000 : 1500)) : this.sticky ? 0 : Math.max(20_000, read);
    this.hideAt = ms > 0 ? Date.now() + ms : 0;
    this.hideLeft = ms;
    if (tucked) this.setTuck(true);
    // (one you opened yourself stays open)
    else if (this.sticky && !ms && opts.prio !== PRIO.you) this.armTuck(tuckMs(chars));
    this.announce(opts);
    if (!this.sticky && opts.key !== "♪" && !opts.fold) this.lastSaid = { text, opts, at };
    // another bubble took the place of the one you were in
    if (this.bubbleKeys) this.bubble.focus({ preventScroll: true });
    if (ms > 0 && !this.hovering && !this.bubbleKeys && !this.menuOpen) this.hideTimer = window.setTimeout(() => this.hideBubble(), ms);
  };

  /** Stop a timed bubble's clock (you're pointing at it, reading it from the keyboard, or the menu is over it). */
  private pauseHide() {
    clearTimeout(this.hideTimer);
    if (this.hideAt) this.hideLeft = Math.max(0, this.hideAt - Date.now());
  }
  /** …and let it run on from where it was: brushing past one doesn't make it stay longer. */
  private resumeHide() {
    clearTimeout(this.hideTimer);
    if (!this.hideAt || !this.bubbleVisible || this.menuOpen || this.bubbleKeys || this.hovering) return;
    const ms = Math.max(1200, this.hideLeft);
    this.hideAt = Date.now() + ms;
    this.hideTimer = window.setTimeout(() => this.hideBubble(), ms);
  }

  /** You closed it (×, or Esc on one without a question): not an answer, so what it means is up to the bubble. */
  closeBubble() {
    const was = this.current?.opts;
    if (!this.bubbleVisible || !was) return;
    this.hideBubble();
    was.onClose?.();
  }
  private shownAt = 0;

  hideBubble() {
    const was = this.bubbleVisible;
    if (was) this.left = { key: this.currentKey, rect: this.backRect(), at: Date.now() };
    clearTimeout(this.hideTimer);
    clearTimeout(this.tuckTimer);
    this.hideAt = 0;
    this.tucked = false;
    if (this.bubbleKeys) { this.bubbleKeys = false; this.giveKeys(); }
    this.hovering = false;
    this.b.talkUntil = 0;
    this.bubble.classList.remove("show");
    this.sticky = false;
    const gone = this.current;
    this.current = null;
    if (was) gone?.opts.onHide?.();
    clearTimeout(this.stayTimer);
    this.b.stayPut(false);
    if (!was) return; // already hidden: the next one, if any, is on its way
    // it stays in line until then, so it can still be taken back (and counts as waiting)
    clearTimeout(this.nextTimer);
    this.nextTimer = window.setTimeout(() => {
      if (this.bubbleVisible && this.sticky) return; // it comes when that one is answered
      const now = Date.now();
      this.queue = this.queue.filter((q) => now - q.at < STALE);
      const next = this.queue.shift();
      if (next) this.show(next);
    }, 350);
  }

  /** the bubble up has something to answer */
  get asks() { return this.bubbleVisible && this.sticky; }
  get bubbleVisible() { return this.bubble.classList.contains("show"); }

  /** Where it is, in his box's px (null: nothing up). For what else hangs beside him. */
  bubbleBox(): { x0: number; y0: number; x1: number; y1: number } | null {
    return this.bubbleVisible && !this.menuOpen ? { x0: this.pos.x, y0: this.pos.y, x1: this.pos.x + this.bw, y1: this.pos.y + this.bh } : null;
  }

  /** from the middle of his head to a bubble beside it: clear of his hair */
  private static readonly BESIDE = 104;

  /** Right of his head, unless it doesn't fit there or he's holding something up on that side. */
  private pickSide(keep = false) {
    const x = CX + this.at.x, room = (s: number) => (s > 0 ? this.vis.x1 - x : x - this.vis.x0) >= Overlay.BESIDE + this.bw;
    if (keep && this.side && room(this.side)) return;
    const p = this.b.pose, f = Math.sign(this.b.facing || 1);
    const up = (s: number) => (s * f > 0 ? !!p.propR && p.aR1 > 80 : !!p.propL && p.aL1 > 80);
    const first = up(1) && !up(-1) ? -1 : 1;
    this.side = room(first) ? first : room(-first) ? (-first as 1 | -1) : 0;
  }

  /** It hangs by his head but doesn't bob with it: small moves are ignored, a real one it follows softly. */
  private follow() {
    const p = this.b.pose, a = this.at, now = performance.now(), dt = a.t ? Math.min(0.1, (now - a.t) / 1000) : 0;
    a.t = now;
    const d = Math.hypot(p.x - a.x, p.y - a.y);
    if (d > 14) a.moving = true; else if (d < 1) a.moving = false;
    if (!a.moving) return a;
    const k = 1 - Math.exp(-9 * dt);
    a.x += (p.x - a.x) * k; a.y += (p.y - a.y) * k;
    return a;
  }

  /** Keep the bubble by his head, and the ring and quick buttons with him. Called each frame; touches DOM only on change. */
  place() {
    const p = this.b.pose;
    if (this.bubbleVisible) this.placeBubble();
    // the focus ring stays by his head, wherever the bubble goes (one right above him keeps its buttons clear of it)
    const over = !this.side && this.bubbleBox();
    const ringY = Math.max(Math.round(Math.max(4, HIP_Y + p.y + NECK + FACE - 128)) + 34, over ? Math.round(over.y1) + 8 : 0);
    const ring = `translate(${Math.round(Math.min(W - 12, Math.max(12, CX + p.x)) + 56)}px, ${ringY}px)`;
    if (ring !== this.ringAt) { this.ringAt = ring; this.ring.style.transform = ring; }
    this.placeChips();
  }
  private ringAt = "";

  private placeBubble() {
    const held = this.hovering || (this.sticky && !this.tucked); // buttons up: they hold still while he dances or hops
    const a = held ? this.hold : this.follow();
    this.vis = this.visibleArea(); // he may have walked on since it opened
    const v = this.vis, hx = CX + a.x, face = HIP_Y + a.y + NECK + FACE, talk = this.form === "talk";
    if (this.side && (this.side > 0 ? hx + Overlay.BESIDE + this.bw > v.x1 + 1 : hx - Overlay.BESIDE - this.bw < v.x0 - 1)) this.pickSide();
    const edge = this.waiting && !this.tucked ? 14 * this.bz : 0; // room for the edges of the ones behind it
    let x: number, y: number;
    if (this.side) {
      x = this.side > 0 ? hx + Overlay.BESIDE : hx - Overlay.BESIDE - this.bw;
      // a balloon grows up from beside his mouth; a slip hangs by his hand, a tall one reaching higher
      y = talk ? face - 49 - this.bh : Math.min(face - 57, face + 11 - this.openH);
    } else {
      // no room beside him (his window is only his own box): above his hair, and over what he's holding up
      const lift = held ? (this.hold.lift = Math.max(this.hold.lift, this.liftNow())) : this.liftNow();
      x = hx - this.bw / 2;
      y = face - 128 - lift - this.bh - (talk ? 12 : 0);
    }
    x = Math.round(Math.max(v.x0, Math.min(v.x1 - this.bw, x)));
    y = Math.round(Math.max(Math.min(4, v.y0) + 4 + edge, Math.min(v.y1 - this.bh - 4, y)));
    if (talk) this.shy(x, y);
    if (x === this.pos.x && y === this.pos.y) return;
    this.pos = { x, y };
    this.bubble.style.setProperty("--x", `${x}px`);
    this.bubble.style.setProperty("--y", `${y}px`);
    this.bubble.style.setProperty("--from", String(this.side));
    if (!talk) return;
    // the tail: out of the edge nearest him, to just off his mouth
    const z = this.bz, w = this.bw / z, h = this.bh / z;
    const tx = (hx + this.side * (Overlay.BESIDE + 2) - x) / z, ty = this.side ? (face - 19 - y) / z : h + 13;
    const tail = ty > h + 8 ? { base: this.side > 0 ? 34 : this.side < 0 ? w - 34 : Math.max(34, Math.min(w - 34, tx)), x: tx, y: ty, width: 20 } : null;
    const moved = !tail !== !this.tail || !!tail && Math.hypot(tail.x - this.tail!.x, tail.y - this.tail!.y) + Math.abs(tail.base - this.tail!.base) > 0.6;
    this.tail = tail;
    if (moved) this.drawInk();
  }

  /** You're working right there: what he says fades back so you can see behind it. (Its clock runs on.) */
  private shy(x: number, y: number) {
    const c = this.cursorRig, pad = 26;
    this.bubble.classList.toggle("shy", c.x > x - pad && c.x < x + this.bw + pad && c.y > y - pad && c.y < y + this.bh + pad + 20);
  }

  setRing(on: boolean, frac = 0, label = "", kind: "work" | "break" = "work") {
    this.ring.classList.toggle("show", on);
    if (!on) return;
    this.ring.classList.toggle("break", kind === "break");
    const c = 2 * Math.PI * 18;
    this.ringArc.style.strokeDasharray = `${c}`;
    this.ringArc.style.strokeDashoffset = `${c * (1 - frac)}`;
    this.ringText.textContent = label;
  }

  setBadge(state: "off" | "on" | "active") {
    this.badge.className = `badge ${state}`;
  }

  // ------------------------------------------------------------------ right-click menu
  //
  // Follows the usual context-menu conventions (WAI-ARIA menu pattern, Windows / Apple menu
  // guidance, NN/g's menu checklist):
  //   · it takes the keyboard while open and gives it back on close: ↑ ↓ ← → Home End move,
  //     Enter / Space choose (switches flip and stay open), a letter jumps to the next item
  //     starting with it, Esc or clicking elsewhere closes;
  //   · things stay where you expect them: always three tiles, the alerts in their own group
  //     at the top of the list, switch rows that don't change height when flipped;
  //   · every item is labelled (no icon-only buttons), items that open something more end in "…",
  //     and "Hide buddy" sits apart from Settings in the footer.

  private build: (() => MenuModel) | null = null;
  private anchor = { x: CX, y: 200 };
  private menuTick = 0;
  private menuOpenedAt = 0;
  private menuEntered = false;
  private menuLeftAt = 0;
  private cursorRig = { x: -1e9, y: -1e9 };
  /** the menu has the keyboard (so a click in another app closes it, like any menu) */
  private menuFocused = false;

  /** Open the menu at `at` (rig px, usually the click point). `build` is re-run by refreshMenu(). */
  openMenu(build: () => MenuModel, at?: { x: number; y: number }) {
    this.build = build;
    this.find.value = "";
    this.findSel = 0;
    this.bubbleKeys = false; // the menu has the keyboard now
    const p = this.b.pose;
    this.anchor = at ?? { x: CX + p.x, y: HIP_Y + p.y + NECK + FACE };
    if (!this.sticky) this.hideBubble();
    this.pauseHide();
    this.render();
    this.menu.classList.remove("show");
    void this.menu.offsetWidth; // restart pop animation
    this.menu.classList.add("show");
    this.menuOpen = true;
    // the quick buttons beside his head step back while the menu is open: the menu has the same
    // switches, and when it opens on his left they'd sit on top of it
    this.chipBox?.classList.add("under-menu");
    // a bubble with buttons steps back too, and its time to answer doesn't run out behind the menu
    this.bubble.classList.add("under-menu");
    clearTimeout(this.hideTimer);
    this.b.held = false;
    void this.b.play("menuHold", undefined, { force: true }); // stay put while the menu is open…
    this.b.held = true; // …whatever else asks for his attention meanwhile
    this.menuOpenedAt = performance.now();
    this.menuEntered = false;
    this.menuLeftAt = 0;
    this.menuFocused = false;
    clearInterval(this.menuTick);
    this.menuTick = window.setInterval(() => this.checkMenuLeave(), 200);
    // take the keyboard; if Windows says no, the old "move away to close" keeps working
    invoke<boolean>("menu_focus", { take: true }).then((ok) => {
      if (!this.menuOpen) return;
      this.menuFocused = !!ok;
      if (!ok) return;
      if (this.find.isConnected) this.find.focus();
      else this.focusItem(this.items()[0]);
    }).catch(() => {});
  }

  /** Re-render in place (a toggle flipped, settings changed) without moving or re-animating. */
  refreshMenu() {
    if (!this.menuOpen || !this.build) return;
    // you're typing: only what fits is worked out again
    if (this.find.value.trim() && this.findList.isConnected) { this.model = this.build(); this.drawFind(); return; }
    const box = document.activeElement === this.find;
    // keep the keyboard on the same item across the re-render
    const focused = document.activeElement as HTMLElement | null;
    const key = focused && this.menu.contains(focused) ? focused.dataset.key : undefined;
    this.render();
    if (box) { this.find.focus(); return; }
    // (after Less its own row is gone: More… is where you came from)
    if (key) this.focusItem(this.menu.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`)
      ?? this.menu.querySelector<HTMLElement>(key.startsWith("alert") ? ".ma-more" : ".ml-more") ?? undefined);
  }

  /** When the menu last closed — lets a second right-click close it instead of re-opening. */
  menuClosedAt = 0;

  /** `restore`: give the keyboard back to the window you were in (not when you clicked another app: it has it). */
  closeMenu(restore = true) {
    clearInterval(this.menuTick);
    const wasOpen = this.menuOpen;
    if (wasOpen) this.menuClosedAt = performance.now();
    this.menu.classList.remove("show");
    this.closeSub();
    this.hideTip();
    const hadFocus = this.menuFocused;
    this.menuOpen = false;
    this.chipBox?.classList.remove("under-menu");
    this.bubble.classList.remove("under-menu");
    if (wasOpen) this.resumeHide();
    this.menuFocused = false;
    this.build = null;
    if (hadFocus && restore) invoke("menu_focus", { take: false }).catch(() => {});
    this.b.held = false;
    if (this.b.actionName === "menuHold") this.b.stop(); // free to wander again
  }

  /** Cursor in screen physical px (from Rust); drives "close when you move away". */
  onCursor(sx: number, sy: number) {
    const w = this.b.world, o = w.windowOrigin(), s = w.scale;
    this.cursorRig = { x: (sx - o.x) / s, y: (sy - o.y) / s };
  }

  /** Only when the menu couldn't take the keyboard: then a click elsewhere never reaches us, so
   *  moving away (or never coming in) closes it instead. */
  private checkMenuLeave() {
    if (!this.menuOpen || this.menuFocused) return;
    const m = this.menu, c = this.cursorRig, pad = 18;
    let inside = c.x >= m.offsetLeft - pad && c.x <= m.offsetLeft + m.offsetWidth + pad
      && c.y >= m.offsetTop - pad && c.y <= m.offsetTop + m.offsetHeight + pad;
    if (!inside && this.sub.classList.contains("show")) {
      inside = c.x >= this.sub.offsetLeft - pad && c.x <= this.sub.offsetLeft + this.sub.offsetWidth + pad
        && c.y >= this.sub.offsetTop - pad && c.y <= this.sub.offsetTop + this.sub.offsetHeight + pad;
    }
    // beside him: on him, or crossing the gap from him to the menu, counts as inside too
    if (!inside && this.menuSide) {
      const r = m.getBoundingClientRect(), h = this.host.getBoundingClientRect(), k = h.width / W || 1;
      const mt = (r.top - h.top) / k, mb = (r.bottom - h.top) / k;
      const bx = CX + this.b.pose.x, half = Overlay.BODY_HALF + Overlay.MENU_GAP + pad;
      inside = c.x >= bx - half && c.x <= bx + half && c.y >= Math.min(mt, HIP_Y - 160) - pad && c.y <= Math.max(mb, HIP_Y + 40) + pad;
    }
    const now = performance.now();
    if (inside) { this.menuEntered = true; this.menuLeftAt = 0; return; }
    if (!this.menuEntered) { if (now - this.menuOpenedAt > 8000) this.closeMenu(); return; }
    if (!this.menuLeftAt) this.menuLeftAt = now;
    else if (now - this.menuLeftAt > 1200) this.closeMenu();
  }

  /** Every item, in the order the keyboard walks them. */
  private items() { return [...this.menu.querySelectorAll<HTMLElement>('[role^="menuitem"]')]; }

  private focusItem(el?: HTMLElement) {
    if (!el) return;
    for (const it of this.items()) it.tabIndex = it === el ? 0 : -1; // roving tabindex
    el.focus({ preventScroll: false });
  }

  private menuKey(e: KeyboardEvent) {
    const items = this.items();
    const i = items.indexOf(document.activeElement as HTMLElement);
    const go = (k: number) => {
      e.preventDefault();
      // the box is one of the stops, between the last item and the first
      if ((k < 0 || k >= items.length) && this.find.isConnected) return this.find.focus();
      this.focusItem(items[(k + items.length) % items.length]);
    };
    switch (e.key) {
      case "ArrowDown": case "ArrowRight": return go(i + 1);
      case "ArrowUp": case "ArrowLeft": return go(i < 0 ? items.length - 1 : i - 1);
      case "Home": return go(0);
      case "End": return go(items.length - 1);
      case "Tab": return go(e.shiftKey ? i - 1 : i + 1); // stays inside the menu
      case "Enter": case " ":
        if (i >= 0) { e.preventDefault(); items[i].click(); }
        return;
    }
    // letters go in the box, wherever you are in the menu (it has the keyboard before the letter lands)
    if ((e.key.length === 1 && /\S/.test(e.key) || e.key === "Backspace") && !e.ctrlKey && !e.altKey && !e.metaKey && this.find.isConnected) this.find.focus();
  }

  /** What you type in the box at the top, and which of its rows is picked. */
  private findRows: FindRow[] = [];
  private findSel = 0;
  private model: MenuModel | null = null;

  private findKey(e: KeyboardEvent) {
    e.stopPropagation(); // the box keeps its keys
    if (e.isComposing) return;
    const n = this.findRows.length, items = this.items(), typed = !!this.find.value.trim();
    const pick = (k: number) => { e.preventDefault(); if (n) { this.findSel = (k + n) % n; this.drawFind(); } };
    if (e.key === "Escape") { // first what you typed goes, then the menu
      e.preventDefault();
      if (!this.find.value) return this.closeMenu();
      this.find.value = "";
      return this.findTyped();
    }
    if (e.key === "ArrowDown" || e.key === "Tab" && !e.shiftKey) { if (typed) return pick(this.findSel + 1); e.preventDefault(); return this.focusItem(items[0]); }
    if (e.key === "ArrowUp" || e.key === "Tab") { if (typed) return pick(this.findSel - 1); e.preventDefault(); return this.focusItem(items[items.length - 1]); }
    if (e.key === "Enter") { e.preventDefault(); if (typed) this.runFind(this.findRows[this.findSel]); }
  }

  private findTyped() {
    this.findSel = 0;
    this.hideTip();
    const v = this.find.value.trim();
    this.model?.find?.typed(v);
    if (v) this.drawFind();
    else if (this.findList.isConnected) this.refreshMenu(); // the menu again, as it is now
  }

  private runFind(r?: FindRow) {
    if (!r?.fn) return;
    if (r.stays) { r.fn(); this.drawFind(); return; }
    this.closeMenu();
    r.fn();
  }

  /** The menu makes way for what fits what you typed. It keeps its size, so nothing jumps while you type. */
  private drawFind() {
    const M = this.model, body = this.menu.querySelector<HTMLElement>(".m-body"), v = this.find.value.trim();
    if (!M?.find || !v || !this.menuOpen) return;
    const list = this.findList;
    if (body && !body.hidden) {
      this.closeSub();
      this.menu.scrollTop = 0;
      const room = this.menu.clientHeight - body.offsetTop - parseFloat(getComputedStyle(this.menu).paddingBottom);
      list.style.height = `${Math.round(Math.max(120, Math.min(body.offsetHeight, room)))}px`;
      body.hidden = true;
      this.menu.appendChild(list);
      list.scrollTop = 0;
    }
    this.findRows = M.find.rows(v, M);
    this.findSel = Math.min(this.findSel, Math.max(0, this.findRows.length - 1));
    list.innerHTML = this.findRows.map((r, k) => `<div class="mr${k === this.findSel ? " sel" : ""}${r.fn ? "" : " mr-info"}" role="option" id="mr${k}" aria-selected="${k === this.findSel}">${icon(r.icon)}<span class="mr-t"><b>${esc(r.label)}</b><small>${esc(r.sub)}</small></span></div>`).join("");
    [...list.children].forEach((el, k) => (el as HTMLElement).onclick = (ev) => { ev.stopPropagation(); this.findSel = k; this.runFind(this.findRows[k]); this.find.focus(); });
    this.find.setAttribute("aria-activedescendant", `mr${this.findSel}`);
    this.find.setAttribute("aria-expanded", "true");
    list.children[this.findSel]?.scrollIntoView({ block: "nearest" });
    this.paintFade(list);
  }

  /** Part of the window that's actually on screen and not under the taskbar (rig px). */
  /** his window is the whole screen (Smooth movement), not just his own box */
  private winWide() { return this.b.world.winRect.w > W * this.b.world.scale * 1.5; }
  /** how many quick buttons are up, and the space they take beside him (rig px) */
  chipsWide() { return [...this.chipEls.values()].some((c) => c.classList.contains("show")) && !this.chipBox?.classList.contains("flip") ? Overlay.CHIP * this.uiZoom() + 8 : 0; }

  private visibleArea() {
    const w = this.b.world, s = w.scale, o = w.windowOrigin();
    const k = w.monitorAt(w.fx).work;
    const bottom = Math.min(k.y + k.h, w.floorY());
    // the window: just the buddy's box, or (smooth movement) the whole monitor
    const r = Number.isFinite(w.winRect.x) ? w.winRect : { x: o.x, y: o.y, w: W * s, h: H * s };
    const e = this.winWide() ? 10 : 4; // clear of the screen's edge
    const v = {
      x0: (Math.max(r.x, k.x) - o.x) / s + e, y0: (Math.max(r.y, k.y) - o.y) / s + 4,
      x1: (Math.min(r.x + r.w, k.x + k.w) - o.x) / s - e, y1: (Math.min(r.y + r.h, bottom) - o.y) / s - 4,
    };
    // monitors not known yet / weird geometry: fall back to the whole window
    if (!(v.x1 - v.x0 > 120 && v.y1 - v.y0 > 120)) return { x0: 4, y0: 4, x1: W - 4, y1: H - 4 };
    return v;
  }

  private boxOf(el: HTMLElement): Box {
    const r = el.getBoundingClientRect();
    return { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
  }

  private hookMore(el: HTMLElement, it: MenuAct) {
    if (!it.more?.length) return;
    el.addEventListener("pointerenter", (e) => {
      this.subFrom = { x: e.clientX, y: e.clientY };
      this.openSub(el, it.more!);
    });
    el.addEventListener("pointermove", (e) => { this.subFrom = { x: e.clientX, y: e.clientY }; });
    el.addEventListener("keydown", (e) => {
      if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
      e.preventDefault();
      this.openSub(el, it.more!);
      this.sub.querySelector("button")?.focus();
    });
  }

  private openSub(from: HTMLElement, acts: MenuAct[]) {
    this.subActs = acts;
    this.subFor = from;
    this.sub.innerHTML = "";
    const body = document.createElement("div");
    body.className = "menu-sub-body fade-scroll";
    acts.forEach((it, k) => {
      const b = document.createElement("button");
      b.type = "button";
      b.setAttribute("role", "menuitem");
      b.tabIndex = -1;
      b.dataset.label = it.label;
      b.dataset.key = `sub${k}`;
      b.innerHTML = `${icon(it.icon)}<span>${esc(it.label)}</span>`;
      b.onclick = (ev) => { ev.stopPropagation(); this.closeMenu(); it.fn(); };
      body.appendChild(b);
    });
    this.sub.appendChild(body);
    this.sub.classList.add("show");
    from.setAttribute("aria-expanded", "true");
    this.placeSub();
    this.paintFade(body);
    body.onscroll = () => this.paintFade(body);
  }

  private paintFade(el: HTMLElement) {
    const fade = scrollFade(el.scrollTop, el.clientHeight, el.scrollHeight);
    el.classList.add("fade-scroll");
    el.style.setProperty("--fade-t", `${fade.top}px`);
    el.style.setProperty("--fade-b", `${fade.bottom}px`);
  }

  private placeSub() {
    if (!this.subFor) return;
    const v = this.visibleArea();
    const host = this.host.getBoundingClientRect();
    const k = this.host.offsetWidth ? host.width / this.host.offsetWidth : 1;
    const mr = this.menu.getBoundingClientRect();
    const ir = this.subFor.getBoundingClientRect();
    const sw = this.sub.offsetWidth, sh = this.sub.offsetHeight;
    const menuRight = (mr.right - host.left) / k, menuLeft = (mr.left - host.left) / k;
    const top = (ir.top - host.top) / k;
    if (menuRight + 6 + sw <= v.x1) {
      this.subSide = "right";
      this.sub.style.left = `${Math.round(menuRight + 6)}px`;
    } else {
      this.subSide = "left";
      this.sub.style.left = `${Math.round(menuLeft - 6 - sw)}px`;
    }
    this.sub.style.top = `${Math.round(Math.min(v.y1 - sh, Math.max(v.y0, top)))}px`;
  }

  private subKey(e: KeyboardEvent) {
    const items = [...this.sub.querySelectorAll<HTMLButtonElement>("button")];
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    const go = (k: number) => { e.preventDefault(); items[(k + items.length) % items.length]?.focus(); };
    if (e.key === "ArrowDown") return go(i + 1);
    if (e.key === "ArrowUp") return go(i < 0 ? items.length - 1 : i - 1);
    if (e.key === "ArrowLeft" || e.key === "Escape") {
      e.preventDefault();
      const back = this.subFor;
      this.closeSub();
      if (back) this.focusItem(back);
      if (e.key === "Escape") this.closeMenu();
      return;
    }
    if ((e.key === "Enter" || e.key === " ") && i >= 0) { e.preventDefault(); items[i].click(); }
  }

  private closeSub() {
    this.sub.classList.remove("show");
    this.sub.innerHTML = "";
    this.subFor?.setAttribute("aria-expanded", "false");
    this.subFor = null;
    this.subHold = false;
    this.subActs = [];
  }

  /** Keep the flyout open while the pointer travels the safe triangle toward it. */
  private guardSub(e: PointerEvent) {
    if (!this.menuOpen || !this.sub.classList.contains("show") || !this.subFor) return;
    const p = { x: e.clientX, y: e.clientY };
    if (pointInBox(p.x, p.y, this.boxOf(this.subFor), 2) || pointInBox(p.x, p.y, this.boxOf(this.sub), 2) || this.subHold) {
      if (pointInBox(p.x, p.y, this.boxOf(this.subFor), 2)) this.subFrom = p;
      return;
    }
    if (inSafeTriangle(p.x, p.y, this.subFrom, this.boxOf(this.sub), this.subSide)) return;
    this.closeSub();
  }

  private render() {
    const M = this.model = this.build!();
    let m: HTMLElement = this.menu;
    this.closeSub();
    m.innerHTML = "";
    m.setAttribute("role", "menu");
    m.setAttribute("aria-label", "Deskbud");
    const act = (it: MenuAct) => (ev: Event) => { ev.stopPropagation(); this.closeMenu(); it.fn(); };
    const item = (cls: string, parent: HTMLElement, html: string, label: string, key: string, role = "menuitem") => {
      const e = btn(cls, parent, html);
      e.setAttribute("role", role);
      e.tabIndex = -1;
      e.dataset.label = label;
      e.dataset.key = key;
      return e;
    };
    const group = (cls: string, label: string) => { const g = div(cls, m); g.setAttribute("role", "group"); g.setAttribute("aria-label", label); return g; };

    // header: what's going on right now, with its one action (Stop a focus round)
    const head = div("mh", m);
    head.innerHTML = `<div class="mh-t"><b>${esc(M.title)}</b><span>${esc(M.status)}</span></div>`;
    if (M.statusAct) {
      const e = item("mh-a", head, `${icon(M.statusAct.icon)}<span>${M.statusAct.label}</span>`, M.statusAct.label, "status");
      e.onclick = act(M.statusAct);
    }

    // the box: what you type finds anything, or is something for him to do
    if (M.find) {
      if (M.find.asks) { const q = div("mfq", m); q.id = "mfq"; q.textContent = M.find.asks; }
      this.find.placeholder = M.find.asks ? "Your answer" : "What do you need?";
      this.find.setAttribute("aria-label", M.find.asks || "What do you need? Find anything, or tell him what to do");
      this.find.setAttribute("aria-expanded", "false");
      this.find.removeAttribute("aria-activedescendant");
      m.appendChild(this.findBox);
    }
    m = div("m-body", m);

    // big tiles: always three, always in the same place
    const tiles = group("mt", "Quick actions");
    M.tiles.forEach((it, k) => {
      const e = item(`mt-b${it.accent ? " accent" : ""}`, tiles, `${icon(it.icon)}<span>${it.label}</span>${it.hint ? `<small>${it.hint}</small>` : ""}`, it.label, `tile${k}`);
      e.onclick = act(it);
    });

    // focus length chips (or +5 min / skip while a round runs): one click, no panel needed
    if (M.chips.length) {
      const g = group("mc", "Focus length");
      M.chips.forEach((c, k) => {
        const e = item(`mc-b${c.on ? " on" : ""}`, g, `<span>${c.label}</span>`, c.label, `chip${k}`);
        e.setAttribute("aria-label", c.aria);
        e.dataset.tip = c.aria;
        e.onclick = (ev) => { ev.stopPropagation(); this.closeMenu(); c.fn(); };
      });
      if (M.custom) this.customChip(g, M.custom, item);
    }

    // things that want you right now, in their own group so the list below never shifts
    if (M.alerts.length) {
      const g = group("ma", "Needs you");
      M.alerts.forEach((it, k) => {
        // (meeting titles, questions and repo names: text, never markup)
        const e = item(`ma-b${it.expands ? " ma-more" : it.collapses ? " ma-more ma-less" : ""}`, g, `${icon(it.icon)}<span>${esc(it.label)}</span>`, it.label, `alert${k}`);
        if (it.tip) { e.dataset.tip = it.tip; e.setAttribute("aria-description", it.tip); }
        if (it.expands) { e.setAttribute("aria-expanded", "false"); e.setAttribute("aria-haspopup", "menu"); e.onclick = (ev) => { ev.stopPropagation(); it.fn(); }; this.hookMore(e, it); }
        else e.onclick = it.collapses ? (ev) => { ev.stopPropagation(); it.fn(); } : act(it);
      });
    }

    // everything else, compact: one list, two to a row (groups of an odd size left holes in the middle)
    const list = group("ml", "More");
    M.items.forEach((it, k) => {
      const e = item(`ml-b${it.expands ? " ml-more" : it.collapses ? " ml-less" : ""}`, list, `${icon(it.icon)}<span>${it.label}</span>`, it.label, `item${k}`);
      if (it.tip) { e.dataset.tip = it.tip; e.setAttribute("aria-description", it.tip); }
      if (it.expands) { e.setAttribute("aria-expanded", "false"); e.setAttribute("aria-haspopup", "menu"); e.onclick = (ev) => { ev.stopPropagation(); it.fn(); }; this.hookMore(e, it); }
      else e.onclick = it.collapses ? (ev) => { ev.stopPropagation(); it.fn(); } : act(it);
    });

    div("msep", m);

    // mode: pick directly instead of cycling blind
    const seg = group("mseg", "Mode");
    for (const o of M.seg.options) {
      const on = o.value === M.seg.value;
      const e = item(`mseg-b${on ? " on" : ""}`, seg, `${icon(o.icon)}<span>${o.label}</span>`, o.label, `mode-${o.value}`, "menuitemradio");
      e.setAttribute("aria-checked", String(on));
      e.onclick = (ev) => { ev.stopPropagation(); if (!on) M.seg.pick(o.value); };
    }

    // how long, while he's quiet
    if (M.seg.sub) {
      const g = group("mc mc-q", "Quiet for how long");
      for (const o of M.seg.sub) {
        const e = item(`mc-b${o.on ? " on" : ""}`, g, `<span>${o.label}</span>`, o.label, `sub-${o.label}`, "menuitemradio");
        e.setAttribute("aria-checked", String(o.on));
        e.setAttribute("aria-label", o.aria);
        e.dataset.tip = o.aria;
        e.onclick = (ev) => { ev.stopPropagation(); if (!o.on) o.fn(); };
      }
    }

    // switches stay open so you see them flip; the hint is always there, so rows never jump
    const sw = group("msw", "Switches");
    M.toggles.forEach((t, k) => {
      const e = item(`mq${t.on ? " on" : ""}`, sw, `${icon(t.icon)}<span class="mq-l">${t.short ?? t.label}</span><i class="mq-d" aria-hidden="true"></i>`, t.label, `toggle-${t.label}`, "menuitemcheckbox");
      e.setAttribute("aria-checked", String(t.on));
      e.dataset.tip = t.hint;
      e.setAttribute("aria-description", t.hint);
      e.onclick = (ev) => { ev.stopPropagation(); t.fn(); };
    });

    // footer: labelled, with Hide set apart from Settings
    div("msep", m);
    const foot = group("mf", "Deskbud");
    M.footer.forEach((it, k) => {
      const e = item("mf-b", foot, `${icon(it.icon)}<span>${it.label}</span>`, it.label, `foot${k}`);
      e.onclick = act(it);
    });

    this.placeMenu();
  }

  /** "Custom": becomes a minutes field in place. Enter starts it, Esc puts the chip back. */
  private customChip(g: HTMLElement, c: NonNullable<MenuModel["custom"]>, item: (cls: string, parent: HTMLElement, html: string, label: string, key: string) => HTMLButtonElement) {
    const e = item(`mc-b mc-c${c.on ? " on" : ""}`, g, `${icon("pencil")}<span>${c.on ? c.value : "Custom"}</span>`, "Custom", "chip-custom");
    e.setAttribute("aria-label", c.on ? `Focus for ${c.value} minutes (your own length). Change it` : "Focus for a length you choose");
    e.dataset.tip = "Your own length, 1 to 240 minutes";
    e.onclick = (ev) => {
      ev.stopPropagation();
      this.hideTip();
      const f = document.createElement("form");
      f.className = "mc-f";
      f.innerHTML = `<input type="text" inputmode="text" required aria-label="Focus length" value="${c.value}" placeholder="25 or 25m"><span aria-hidden="true">min</span><button type="submit" aria-label="Start focus">${icon("play")}</button>`;
      g.classList.add("typing");
      e.replaceWith(f);
      const inp = f.querySelector("input")!;
      inp.focus(); inp.select();
      const back = () => { g.classList.remove("typing"); f.replaceWith(e); this.focusItem(e); };
      // the field keeps its keys: digits and arrows mustn't jump around the menu
      f.addEventListener("keydown", (k) => {
        k.stopPropagation();
        if (k.key === "Escape") { k.preventDefault(); back(); }
      });
      f.onclick = (k) => k.stopPropagation();
      f.onsubmit = (s) => {
        s.preventDefault();
        const mins = parseDuration(inp.value);
        if (!durationInRange(mins, 1, 240)) { inp.setCustomValidity("1 to 240 minutes, like 25, 25m or 1h 30m"); inp.reportValidity(); f.classList.remove("shake"); void f.offsetWidth; f.classList.add("shake"); return; }
        this.closeMenu();
        c.fn(Math.round(mins));
      };
      inp.oninput = () => inp.setCustomValidity("");
    };
  }

  private tip: HTMLDivElement;
  private tipFor: HTMLElement | null = null;
  private tipTimer = 0;
  private tipHiddenAt = 0;

  /** Point the hint at another item: the first waits a moment, neighbours follow at once. */
  private tipToward(row: HTMLElement | null) {
    if (row === this.tipFor) return;
    const warm = this.tip.classList.contains("show") || performance.now() - this.tipHiddenAt < 300;
    this.hideTip();
    if (!row) return;
    this.tipFor = row;
    if (warm) this.showTip(row);
    else this.tipTimer = window.setTimeout(() => this.showTip(row), 450);
  }

  private showTip(row: HTMLElement) {
    if (!this.menuOpen || !row.isConnected) return;
    const label = row.dataset.label ?? row.querySelector("span")?.textContent ?? "";
    this.tip.innerHTML = `<b>${label.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]!)}</b><span>${row.dataset.tip!.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]!)}</span>`;
    // host coordinates (the host may be scaled with the buddy's size)
    const h = this.host.getBoundingClientRect(), r = row.getBoundingClientRect();
    const k = this.host.offsetWidth ? h.width / this.host.offsetWidth : 1;
    const v = this.visibleArea();
    const z = this.fitZoom(this.tip.offsetWidth, 0, v);
    this.tip.style.setProperty("--mz", String(z));
    const tw = this.tip.offsetWidth * z, th = this.tip.offsetHeight * z;
    const x = Math.min(v.x1 - tw - 4, Math.max(v.x0 + 4, (r.left - h.left) / k + r.width / k / 2 - tw / 2));
    const below = (r.bottom - h.top) / k + 6, above = (r.top - h.top) / k - th - 6;
    const y = below + th <= v.y1 - 4 ? below : Math.max(v.y0 + 4, above);
    this.tip.style.left = `${Math.round(x)}px`;
    this.tip.style.top = `${Math.round(y)}px`;
    this.tip.classList.add("show");
  }

  private hideTip() {
    clearTimeout(this.tipTimer);
    if (this.tip.classList.contains("show")) this.tipHiddenAt = performance.now();
    this.tipFor = null;
    this.tip.classList.remove("show");
  }

  /** The menu and its hints stay full size when the buddy is made smaller (Settings → Size): at 80%
   *  its 11.5px text came out at 9px and its buttons under 24px. Returns the factor to undo his size. */
  private uiZoom() {
    const k = this.host.offsetWidth ? this.host.getBoundingClientRect().width / this.host.offsetWidth : 1;
    return k > 0.1 && k < 1 ? 1 / k : 1;
  }

  /** uiZoom, but no bigger than fits the screen space around him (layout px w × h; h 0 = don't care).
   *  When the window is only his own box (at a screen edge, no smooth movement), a full-size menu
   *  would be wider than the box and run off its side. Never below the plain size. */
  fitZoom(w: number, h = 0, v = this.visibleArea()) {
    const room = Math.min((v.x1 - v.x0 - 8) / Math.max(1, w), h ? (v.y1 - v.y0) * 0.8 / Math.max(1, h) : Infinity);
    return Math.min(this.uiZoom(), Math.max(1, room));
  }

  /** Half his width around his centre (hair and arms), and the gap the menu keeps from him. */
  private static readonly BODY_HALF = 92;
  /** a quick button's size on screen (px): comfortably clickable */
  private static readonly CHIP = 32;
  private static readonly MENU_GAP = 10;
  /** Which side of him the menu opened on (null: over him, there was no room beside him). */
  menuSide: "right" | "left" | null = null;

  /** Beside him, like a context menu: on his right, or his left when the right side has no room,
   *  top level with his hair, kept on screen. With no room on either side (his window is only his
   *  own box: Smooth movement off, or crossing screens) it goes over him as before. */
  private placeMenu() {
    const m = this.menu, v = this.visibleArea(), z = this.fitZoom(m.offsetWidth, 0, v);
    m.style.setProperty("--mz", String(z));
    m.style.maxHeight = `${Math.round((v.y1 - v.y0) / z)}px`;
    // on screen it's z times its layout size, scaled about the point it grows from
    const mw = m.offsetWidth * z, mh = m.offsetHeight * z;
    const p = this.b.pose, bx = CX + p.x, headY = HIP_Y + p.y + NECK + FACE;
    const right = bx + Overlay.BODY_HALF + Overlay.MENU_GAP, left = bx - Overlay.BODY_HALF - Overlay.MENU_GAP;
    this.menuSide = right + mw <= v.x1 ? "right" : left - mw >= v.x0 ? "left" : null;
    let L: number, T: number, ax: number, ay: number;
    if (this.menuSide) {
      L = this.menuSide === "right" ? right : left - mw;
      T = Math.min(v.y1 - mh, Math.max(v.y0, headY - 100));
      ax = this.menuSide === "right" ? L : L + mw; // grows out of his side
      ay = Math.min(T + mh, Math.max(T, headY));
    } else {
      L = Math.min(v.x1 - mw, Math.max(v.x0, this.anchor.x - mw / 2));
      T = Math.min(v.y1 - mh, Math.max(v.y0, this.anchor.y - 28));
      ax = this.anchor.x; ay = this.anchor.y;
    }
    const ox = (ax - L) / z, oy = (ay - T) / z;
    m.style.left = `${Math.round(L - ox * (1 - z))}px`;
    m.style.top = `${Math.round(T - oy * (1 - z))}px`;
    m.style.transformOrigin = `${Math.round(ox)}px ${Math.round(oy)}px`;
    if (!this.menuSide && mw > v.x1 - v.x0 + 1) this.stepIn(mw - (v.x1 - v.x0));
  }

  private stepping = 0;

  /** At a screen edge his box can hang off the screen (walking leaves him 70 px from it, a throw
   *  more), and what's left of the window is narrower than the menu. He steps in from the edge, just
   *  far enough (`short` rig px), and it's placed again. */
  private stepIn(short: number) {
    const w = this.b.world, s = w.scale, o = w.windowOrigin(), k = w.monitorAt(w.fx).work;
    const cutLeft = k.x > o.x + 1, cutRight = k.x + k.w < o.x + W * s - 1;
    if (this.stepping || cutLeft === cutRight) return;
    const [lo, hi] = w.range();
    let want = w.fx + (cutLeft ? 1 : -1) * (short + 2) * s;
    // with Smooth movement: all the way onto the screen, so his window covers it and the menu fits beside him
    if (w.stageMode) {
      const b = w.monitorAt(w.fx).bounds;
      want = cutLeft ? Math.max(want, b.x + CX * s + 1) : Math.min(want, b.x + b.w - (W - CX) * s - 1);
    }
    const from = w.fx, to = Math.min(hi, Math.max(lo, want));
    if (Math.abs(to - from) < 1) return;
    const t0 = performance.now(), ms = 220;
    // with Smooth movement, once he's fully on the screen there's room beside him: the menu would
    // jump from over him to his side, so it waits and pops up there instead
    const wait = w.stageMode;
    if (wait) this.menu.classList.remove("show");
    const frame = () => {
      if (!this.menuOpen) { this.stepping = 0; return; }
      const t = Math.min(1, (performance.now() - t0) / ms), e = 1 - (1 - t) ** 3;
      w.fx = from + (to - from) * e;
      w.applyPosition();
      if (t < 1) this.stepping = requestAnimationFrame(frame);
      else {
        this.stepping = 0;
        this.placeMenu();
        if (wait) { void this.menu.offsetWidth; this.menu.classList.add("show"); }
      }
    };
    this.stepping = requestAnimationFrame(frame);
  }

  /** What takes clicks beside him, each on its own (in his box's px): the screen between them stays yours. */
  interactiveRects(): DOMRect[] {
    const rs: DOMRect[] = [];
    if (this.menuOpen) rs.push(this.menu.getBoundingClientRect());
    if (this.sub.classList.contains("show")) rs.push(this.sub.getBoundingClientRect());
    // a slip takes the mouse; what he says doesn't: you click through it to your work
    if (this.bubbleVisible && this.form === "slip" && !this.current?.opts.fold && !this.menuOpen) {
      const r = this.bubble.getBoundingClientRect(), x = this.bubble.classList.contains("has-more") ? 10 : 2; // (its × sits on the corner)
      rs.push(new DOMRect(r.x - 2, r.y - x, r.width + 2 + x, r.height + 2 + x));
    }
    // (quick buttons hidden under the open menu don't take clicks: the screen behind them does)
    for (const el of this.hitExtras) if (el.classList.contains("show") && !el.closest(".under-menu, .no-room")) rs.push(el.getBoundingClientRect());
    // relative to the buddy's box (it may sit anywhere inside a monitor-sized window)
    const hr = this.host.getBoundingClientRect(), scale = hr.width / W || 1;
    return rs.filter((r) => r.width && r.height).map((r) => new DOMRect((r.x - hr.x) / scale, (r.y - hr.y) / scale, r.width / scale, r.height / scale));
  }
}

export interface MenuAct { label: string; icon: string; fn: () => void; hint?: string; accent?: boolean; /** hover text for the compact list */ tip?: string;
  /** opens more of the menu in place ("More…"): the menu stays open */
  expands?: boolean;
  /** "Less": puts what More… opened away again, and the menu stays open */
  collapses?: boolean;
  /** hover flyout for a More trigger: the items that wait behind it */
  more?: MenuAct[]; }
/** What the box in the menu found. No `fn`: it only tells you something. `stays`: the menu stays open. */
export interface FindRow { icon: string; label: string; sub: string; fn?: () => void; stays?: boolean }
export interface MenuModel {
  title: string;
  status: string;
  /** the box you type in: what fits (`rows`), told of every change (`typed`), and his question that's still open (`asks`) */
  find?: { rows: (v: string, menu: MenuModel) => FindRow[]; typed: (v: string) => void; asks?: string };
  /** the one action that belongs to the status line (e.g. Stop a focus round) */
  statusAct?: MenuAct;
  /** always exactly three, so nothing moves */
  tiles: [MenuAct, MenuAct, MenuAct];
  /** one row of small chips under the tiles: focus lengths, or +5 min / skip while a round runs.
   *  Same height either way, so nothing below moves. `aria` is the full spoken label. */
  chips: { label: string; aria: string; fn: () => void; on?: boolean }[];
  /** the "Custom" chip: your own length (`on` when it's the current one, not one of the chips) */
  custom?: { value: number; on: boolean; fn: (min: number) => void };
  /** things that want you right now (Claude, a question, the shelf…): their own group, first */
  alerts: MenuAct[];
  items: MenuAct[];
  seg: { value: string; options: { value: string; label: string; icon: string }[]; pick: (v: string) => void;
    /** choices that belong to the picked mode (how long Quiet lasts), in a row under it */
    sub?: { label: string; aria: string; on: boolean; fn: () => void }[] };
  /** `hint` is always shown, in both states, so the row never changes height */
  /** `short`: the tile's label when the full one won't fit (the full one is still read out and shown in the hint) */
  toggles: { label: string; short?: string; icon: string; on: boolean; fn: () => void; hint: string }[];
  footer: MenuAct[];
}

function btn(cls: string, parent: HTMLElement, html: string) {
  const b = document.createElement("button");
  b.className = cls;
  b.innerHTML = html;
  parent.appendChild(b);
  return b;
}

function div(cls: string, parent?: HTMLElement) {
  const d = document.createElement("div");
  d.className = cls;
  parent?.appendChild(d);
  return d;
}
