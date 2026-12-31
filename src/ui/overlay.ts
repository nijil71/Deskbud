// HTML overlay above the SVG: speech bubbles, right-click menu, focus ring, badge.
import { PRIO } from "./prio.ts";
import { invoke } from "@tauri-apps/api/core";
import type { Buddy, SayOpts } from "../buddy/buddy";
import { icon, iconize, iconizeWords } from "../shared/icons";
import { keysOf } from "../shared/hotkeys";
import { CX, HIP_Y, NECK, FACE, W, H } from "../buddy/rig";
import { HAND_PROPS } from "../buddy/props";
import type { PoseId } from "../buddy/anims/poses";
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
  /** what scrolls in it, and the part that makes way for what you find */
  private menuIn: HTMLDivElement;
  private menuBody: HTMLDivElement;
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
    this.menu.setAttribute("role", "menu");
    this.menu.tabIndex = -1;
    this.menu.innerHTML = `<svg class="mtail" width="24" height="28" viewBox="0 0 24 28" aria-hidden="true"><path class="mtail-h" d="M3.5 5C9 10.2 14 13 22 15 14 18 9 20.5 3.5 23.7"/><path class="mtail-p" d="M0 3C7 9 13 13 22 15 14 18 7 21 0 26z"/><path class="mtail-l" d="M2 3.5C8 9.5 14 13 22 15 14 18 8 21 2 25"/></svg>`;
    this.menuIn = div("m-in", this.menu);
    this.menuBody = div("m-body", this.menuIn);
    host.appendChild(this.menu);
    this.menu.addEventListener("keydown", (e) => this.menuKey(e));
    // the mouse is off it: nothing is picked, unless the keyboard is on a line or you're typing
    this.menu.addEventListener("pointerleave", () => {
      if (this.find.value.trim()) return;
      const at = document.activeElement as HTMLElement | null;
      this.pick(at?.closest?.(".r") && this.menu.contains(at) ? at.closest<HTMLElement>(".r")!.dataset.key! : "", 150);
    });
    // one box for the menu's whole life: drawing the menu again never loses what you're typing
    this.findBox = div("mfind");
    this.findBox.innerHTML = `<input type="text" role="combobox" aria-autocomplete="list" aria-controls="mfound" autocomplete="off" spellcheck="false" maxlength="600">`;
    this.find = this.findBox.querySelector("input")!;
    this.findBox.addEventListener("click", (e) => e.stopPropagation());
    this.find.addEventListener("input", () => this.findTyped());
    this.find.addEventListener("focus", () => { if (!this.find.value.trim()) this.pick(""); });
    this.find.addEventListener("keydown", (e) => this.findKey(e));
    // (pressing a row while you type mustn't take the keyboard out of the box)
    this.menuIn.addEventListener("pointerdown", (e) => { if (this.menuBody.classList.contains("found") && this.menuBody.contains(e.target as Node)) e.preventDefault(); });
    // ways out: Esc, a click anywhere in the window that isn't the menu, or clicking another app
    document.addEventListener("keydown", (e) => { if (e.key === "Escape" && this.menuOpen) this.closeMenu(); });
    window.addEventListener("blur", () => { if (this.menuOpen && this.menuFocused) this.closeMenu(false); });
    document.addEventListener("pointerdown", (e) => { if (this.menuOpen && !this.menu.contains(e.target as Node)) this.closeMenu(); }, true);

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
      else this.say("Nothing needs you right now", { ms: 6000 });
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

  /** Words that are still coming in: the same balloon, growing with them. Nothing fades or jumps, and
   *  what doesn't fit scrolls up. False: something with a question is up, and that stays. */
  write(key: string, text: string, prio: number): boolean {
    if (this.asks) return false;
    const opts: SayOpts = { key, prio, over: true, thought: true, live: true, ms: 12_000 };
    if (!this.bubbleVisible || this.currentKey !== key || !this.current?.opts.live) { this.show({ text, opts, at: Date.now() }); return true; }
    const from = { w: this.bubble.offsetWidth, h: this.bubble.offsetHeight };
    this.current = { text, opts, at: this.current.at };
    this.fillLive(text);
    this.measure();
    this.place();
    cancelAnimationFrame(this.inkTween);
    this.drawInk();
    this.stretchInk(from, false);
    this.hideAt = Date.now() + opts.ms!;
    this.resumeHide();
    return true;
  }
  /** …and they were nothing to him after all. */
  unwrite(key: string) { if (this.current?.opts.live && this.currentKey === key) this.hideBubble(); }
  private fillLive(text: string) {
    const words = document.createElement("span");
    words.textContent = text;
    this.bubbleText.replaceChildren(words);
  }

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
  private stretchInk(from: { w: number; h: number }, words = true) {
    if (still() || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const w = this.bubble.offsetWidth, h = this.bubble.offsetHeight, t0 = performance.now();
    if (Math.abs(from.w - w) + Math.abs(from.h - h) < 3) return;
    if (words) this.glides.push(this.bubbleText.animate([{ opacity: 0 }, { opacity: 0, offset: .3 }, {}], { duration: 190, easing: "linear" }));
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
    this.bubble.classList.toggle("wide", this.form === "talk" && !opts.live && said.length > 64);
    this.bubble.classList.toggle("live", !!opts.live);
    if (opts.live) this.fillLive(text);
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
    if (!opts.live) this.announce(opts); // (a screen reader would talk over you)
    if (!this.sticky && !opts.live && opts.key !== "♪" && !opts.fold) this.lastSaid = { text, opts, at };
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
  // A short list in plain words that he acts out: point at a line and he shows you what it is. A few lines
  // open a screen of their own in the same place (never a flyout), and the box finds everything else.
  // The usual menu conventions still hold (WAI-ARIA menu pattern, Windows / Apple menu guidance):
  //   · it takes the keyboard while open and gives it back on close: ↑ ↓ Home End Tab move, → opens a screen
  //     (or goes to the small button in a line), ← goes back, Enter / Space choose, Esc goes back, then closes;
  //   · switches flip and stay open; what you type goes in the box, wherever you are;
  //   · one line is picked at a time, whether by the mouse or the keyboard.

  private build: (() => MenuModel) | null = null;
  private anchor = { x: CX, y: 200 };
  private menuTick = 0;
  private menuOpenedAt = 0;
  private menuEntered = false;
  private menuLeftAt = 0;
  private cursorRig = { x: -1e9, y: -1e9 };
  /** the menu has the keyboard (so a click in another app closes it, like any menu) */
  private menuFocused = false;
  /** which screen of it you're on */
  private view = "main";
  /** the line that's picked, by its key */
  private sel = "";
  /** what each drawn line stands for */
  private rows = new Map<string, MenuRow>();
  private poseTimer = 0;
  /** what he's acting out, and what that was when the menu closed (he can carry on from there) */
  private acting: PoseId | undefined;
  shown: PoseId | undefined;
  /** the menu's bottom edge (rig px): it stays there while its screens differ in height */
  private menuFoot = 0;

  /** Open the menu at `at` (rig px, usually the click point). `build` is re-run by refreshMenu(). */
  openMenu(build: () => MenuModel, at?: { x: number; y: number }) {
    this.build = build;
    this.find.value = "";
    this.findSel = 0;
    this.view = "main";
    this.sel = "";
    this.menuFoot = 0;
    this.bubbleKeys = false; // the menu has the keyboard now
    const p = this.b.pose;
    this.anchor = at ?? { x: CX + p.x, y: HIP_Y + p.y + NECK + FACE };
    if (!this.sticky) this.hideBubble();
    this.pauseHide();
    this.menuOpen = true;
    this.render();
    this.menu.classList.remove("show");
    void this.menu.offsetWidth; // restart pop animation
    this.menu.classList.add("show");
    // the quick buttons beside his head step back while the menu is open: when it opens on his left
    // they'd sit on top of it
    this.chipBox?.classList.add("under-menu");
    // a bubble with buttons steps back too, and its time to answer doesn't run out behind the menu
    this.bubble.classList.add("under-menu");
    clearTimeout(this.hideTimer);
    this.b.held = false;
    this.acting = undefined;
    this.shown = undefined;
    this.play(this.model?.rest); // stay put while the menu is open…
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
      if (ok && this.view === "main" && !this.menu.contains(document.activeElement)) this.find.focus({ preventScroll: true });
    }).catch(() => {});
  }

  /** Re-render in place (a switch flipped, settings changed) without moving or re-animating. */
  refreshMenu() {
    if (!this.menuOpen || !this.build) return;
    // you're typing: only what fits is worked out again
    if (this.find.value.trim() && this.view === "main") { this.model = this.build(); this.drawFind(); return; }
    const at = document.activeElement as HTMLElement | null, box = at === this.find;
    if (at?.matches(".mnote textarea")) return; // you're writing a note: nothing moves under your hands
    // keep the keyboard on the same line across the re-render, and the place you had scrolled to
    const key = at && this.menu.contains(at) ? at.dataset.key : undefined, y = this.menuIn.scrollTop;
    this.render();
    this.menuIn.scrollTop = y;
    if (box) this.find.focus({ preventScroll: true });
    else if (key) (this.items().find((e) => e.dataset.key === key) ?? this.menu).focus({ preventScroll: true });
    else if (at === this.menu) this.menu.focus({ preventScroll: true });
  }

  /** When the menu last closed — lets a second right-click close it instead of re-opening. */
  menuClosedAt = 0;

  /** `restore`: give the keyboard back to the window you were in (not when you clicked another app: it has it). */
  closeMenu(restore = true) {
    clearInterval(this.menuTick);
    clearTimeout(this.poseTimer);
    const wasOpen = this.menuOpen;
    if (wasOpen) this.menuClosedAt = performance.now();
    this.menu.classList.remove("show");
    const hadFocus = this.menuFocused;
    this.menuOpen = false;
    this.chipBox?.classList.remove("under-menu");
    this.bubble.classList.remove("under-menu");
    if (wasOpen) this.resumeHide();
    this.menuFocused = false;
    this.build = null;
    if (hadFocus && restore) invoke("menu_focus", { take: false }).catch(() => {});
    this.shown = this.acting;
    this.acting = undefined;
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
    const c = this.cursorRig, pad = 18;
    const r = this.menu.getBoundingClientRect(), h = this.host.getBoundingClientRect(), k = h.width / W || 1;
    const x0 = (r.left - h.left) / k, x1 = (r.right - h.left) / k, y0 = (r.top - h.top) / k, y1 = (r.bottom - h.top) / k;
    let inside = c.x >= x0 - pad && c.x <= x1 + pad && c.y >= y0 - pad && c.y <= y1 + pad;
    // beside him: on him, or crossing the gap from him to the menu, counts as inside too
    if (!inside && this.menuSide) {
      const bx = CX + this.b.pose.x, half = Overlay.REACH + pad;
      inside = c.x >= bx - half && c.x <= bx + half && c.y >= Math.min(y0, HIP_Y - 160) - pad && c.y <= Math.max(y1, HIP_Y + 40) + pad;
    }
    const now = performance.now();
    if (inside) { this.menuEntered = true; this.menuLeftAt = 0; return; }
    if (!this.menuEntered) { if (now - this.menuOpenedAt > 8000) this.closeMenu(); return; }
    if (!this.menuLeftAt) this.menuLeftAt = now;
    else if (now - this.menuLeftAt > 1200) this.closeMenu();
  }

  // ---- he acts it out

  private play(pose: PoseId | undefined) {
    this.acting = pose;
    // what he holds goes on the side that's clear of the menu
    const away = this.menuSide === "right" ? -1 : this.menuSide === "left" ? 1 : 0;
    void this.b.play("menuHold", pose && !still() ? { pose, away } : undefined, { force: true });
  }

  /** The line you're on now (none: he goes back to standing there). A moment later, so running the mouse
   *  down the list doesn't have him start seven things. */
  private actOut(pose: PoseId | undefined, wait: number) {
    clearTimeout(this.poseTimer);
    this.poseTimer = window.setTimeout(() => {
      const p = pose ?? (this.model?.screens[this.view]?.note ? "note" : this.model?.rest); // he writes along
      if (this.menuOpen && p !== this.acting) this.play(p);
    }, wait);
  }

  private pick(key: string, wait = 90) {
    if (key === this.sel) return;
    this.sel = key;
    for (const e of this.menu.querySelectorAll<HTMLElement>(".r")) e.classList.toggle("on", e.dataset.key === key);
    this.actOut(this.rows.get(key)?.pose, wait);
  }

  // ---- choosing

  /** Do what a line says. `keys`: it was chosen from the keyboard, so the keyboard goes along. */
  private choose(r: MenuRow | undefined, keys: boolean) {
    if (!r || r.info) return;
    if (r.opens) return this.goTo(r.opens, keys);
    if (r.on !== undefined || r.stays) { r.fn(); if (this.find.value.trim()) this.drawFind(); return; }
    this.closeMenu();
    r.fn();
  }

  private goTo(view: string, keys: boolean) {
    const from = this.view;
    this.find.value = "";
    this.view = view;
    this.sel = "";
    this.menuIn.scrollTop = 0;
    this.render();
    this.actOut(undefined, 90);
    const note = this.menu.querySelector<HTMLTextAreaElement>(".mnote textarea");
    if (note) { note.focus({ preventScroll: true }); return note.setSelectionRange(note.value.length, note.value.length); }
    if (view === "main" && !keys) return this.find.focus({ preventScroll: true });
    if (!keys) return this.menu.focus({ preventScroll: true });
    // from the keyboard: on the first line, or back on the one that brought you there
    const back = view === "main" ? this.items().find((e) => this.rows.get(e.dataset.key ?? "")?.opens === from || this.rows.get(e.dataset.key ?? "")?.btn?.opens === from) : this.items()[1];
    (back ?? this.items()[0])?.focus();
  }

  /** Every stop of the keyboard, in order (the small button in a line is reached with →). */
  private items() { return [...this.menu.querySelectorAll<HTMLElement>('.now button, .mfind input, .r, .mlen input, .mnote textarea, .mnote button')]; }

  private menuKey(e: KeyboardEvent) {
    const at = document.activeElement as HTMLElement, items = this.items();
    const small = at.closest<HTMLElement>(".r") !== at ? at.closest<HTMLElement>(".r") : null; // on a line's small button
    const i = items.indexOf(small ?? at), row = this.rows.get((small ?? at).dataset?.key ?? "");
    const go = (k: number) => { e.preventDefault(); items[(k + items.length) % items.length]?.focus(); };
    const foot = !!at.closest(".mfoot");
    switch (e.key) {
      case "ArrowDown": return go(i + 1);
      case "ArrowUp": return go(i < 0 ? items.length - 1 : i - 1);
      case "Home": return go(items.findIndex((x) => x.matches(".r")));
      case "End": return go(items.length - 1);
      case "Tab": return go(e.shiftKey ? i - 1 : i + 1); // stays inside the menu
      case "ArrowRight":
        if (foot) return go(i + 1);
        e.preventDefault();
        if (!small && row?.btn) return at.querySelector("button")?.focus();
        if (row?.opens) this.goTo(row.opens, true);
        return;
      case "ArrowLeft":
        if (foot) return go(i - 1);
        e.preventDefault();
        if (small) return small.focus();
        if (this.view !== "main") this.goTo("main", true);
        return;
      case "Escape":
        e.preventDefault(); e.stopPropagation(); // (the window's own Esc closes the menu)
        return this.view === "main" ? this.closeMenu() : this.goTo("main", true);
      case "Enter": case " ":
        if (at.matches("button, .r")) { e.preventDefault(); at.click(); }
        return;
    }
    // letters go in the box, wherever you are in the menu (it has the keyboard before the letter lands)
    if ((e.key.length === 1 && /\S/.test(e.key) || e.key === "Backspace") && !e.ctrlKey && !e.altKey && !e.metaKey) {
      if (this.view !== "main") this.goTo("main", false);
      this.find.focus({ preventScroll: true });
    }
  }

  // ---- the box

  private findRows: MenuRow[] = [];
  private findSel = 0;
  private model: MenuModel | null = null;

  private findKey(e: KeyboardEvent) {
    if (e.isComposing) return e.stopPropagation();
    const typed = !!this.find.value.trim(), n = this.findRows.length;
    if (e.key === "Escape" && this.find.value) { // first what you typed goes, then the menu
      e.preventDefault(); e.stopPropagation();
      this.find.value = "";
      return this.findTyped();
    }
    const step = e.key === "ArrowDown" || e.key === "Tab" && !e.shiftKey ? 1 : e.key === "ArrowUp" || e.key === "Tab" ? -1 : 0;
    if (typed && step) { e.preventDefault(); e.stopPropagation(); if (n) { this.findSel = (this.findSel + step + n) % n; this.drawFind(); } return; }
    if (step || e.key === "Escape") return; // the menu's own keys (menuKey)
    e.stopPropagation(); // the box keeps the rest
    if (e.key === "Enter") { e.preventDefault(); if (typed) this.choose(this.findRows[this.findSel], true); }
  }

  private findTyped() {
    this.findSel = 0;
    const v = this.find.value.trim();
    this.model?.find?.typed(v);
    if (v) this.drawFind();
    else { this.sel = ""; this.actOut(undefined, 90); this.refreshMenu(); } // the menu again, as it is now
  }

  /** The menu makes way for what fits what you typed. It keeps its size, so nothing jumps while you type. */
  private drawFind() {
    const M = this.model, v = this.find.value.trim(), body = this.menuBody;
    if (!M?.find || !v || !this.menuOpen) return;
    if (!body.classList.contains("found")) {
      body.style.height = `${body.offsetHeight}px`;
      body.classList.add("found");
      body.setAttribute("role", "listbox");
      body.setAttribute("aria-label", "What fits");
    }
    this.findRows = M.find.rows(v, M);
    this.findSel = Math.min(this.findSel, Math.max(0, this.findRows.length - 1));
    body.innerHTML = "";
    this.findRows.forEach((r, k) => { const e = this.row(body, r, `find${k}`, "option"); e.id = `find${k}`; e.setAttribute("aria-selected", String(k === this.findSel)); });
    this.find.setAttribute("aria-activedescendant", `find${this.findSel}`);
    this.find.setAttribute("aria-expanded", "true");
    this.sel = "";
    this.pick(`find${this.findSel}`, 250); // (once you pause: not one pose a letter)
    body.children[this.findSel]?.scrollIntoView({ block: "nearest" });
    this.paintFade(body);
  }

  // ---- drawing

  private row(to: HTMLElement, r: MenuRow, key: string, role = r.on === undefined ? "menuitem" : "menuitemcheckbox") {
    const e = div(`r${r.waits ? " waits" : ""}${r.info ? " info" : ""}`, to);
    const value = r.on !== undefined ? (r.on ? "On" : "Off") : r.value;
    // (meeting titles, questions and file names: text, never markup)
    e.innerHTML = `<span class="r-t"><b>${esc(r.label)}</b>${r.small ? `<small>${esc(r.small)}</small>` : ""}</span>${value ? `<span class="r-v">${esc(value)}</span>` : ""}${r.opens && !r.btn ? `<span class="r-v" aria-hidden="true">›</span>` : ""}`;
    e.setAttribute("role", role);
    e.tabIndex = -1;
    e.dataset.key = key;
    e.dataset.label = r.label;
    if (role === "menuitemcheckbox") e.setAttribute("aria-checked", String(!!r.on));
    if (r.opens) e.setAttribute("aria-haspopup", "menu");
    this.rows.set(key, r);
    // (moved, not just under the pointer: a screen that opens beneath it picks nothing by itself)
    e.addEventListener("pointermove", () => { this.pick(key); if (role === "option") this.findSel = this.findRows.indexOf(r); });
    e.addEventListener("focus", () => this.pick(key));
    e.addEventListener("click", (ev) => { ev.stopPropagation(); this.choose(r, ev.detail === 0); });
    if (r.btn) {
      const b = btn("r-b", e, esc(r.btn.label));
      b.type = "button";
      b.tabIndex = -1;
      b.setAttribute("aria-label", r.btn.aria);
      b.setAttribute("role", "menuitem");
      b.addEventListener("focus", () => this.pick(key));
      b.addEventListener("click", (ev) => { ev.stopPropagation(); if (r.btn!.opens) this.goTo(r.btn!.opens, ev.detail === 0); else r.btn!.fn?.(); });
    }
    if (key === this.sel) e.classList.add("on");
    return e;
  }

  private render() {
    const M = this.model = this.build!(), inn = this.menuIn;
    if (this.view !== "main" && !M.screens[this.view]?.rows.length) this.view = "main"; // (nothing waits any more)
    this.rows.clear();
    inn.innerHTML = "";
    this.menu.setAttribute("aria-label", this.view === "main" ? "Deskbud" : M.screens[this.view].title);
    const list = (to: HTMLElement, rows: (MenuRow | MenuHead | "line")[]) => rows.forEach((r) => {
      if (r === "line") div("mline", to).setAttribute("role", "separator");
      else if ("head" in r) div("mhead", to).textContent = r.head;
      else this.row(to, r, `${this.view} ${r.label.replace(/\d+/g, "#")}`); // (the minutes count down)
    });

    if (this.view !== "main") {
      const S = M.screens[this.view], top = div("mtop", inn);
      const back = this.row(top, { label: "‹ Back", fn() {}, opens: "main" }, "back");
      back.setAttribute("aria-label", "Back");
      back.querySelector(".r-v")?.remove();
      div("mtitle", top).textContent = S.title;
      const body = this.menuBody = div("m-body", inn);
      if (S.note) { this.noteBox(body, S.note); div("mline", body).setAttribute("role", "separator"); }
      list(body, S.rows);
      if (S.minutes) this.minutes(body, S.minutes);
      return this.placeMenu();
    }

    if (M.card) {
      const c = div("now", inn);
      c.setAttribute("role", "group");
      c.setAttribute("aria-label", M.card.title);
      c.innerHTML = `<b>${esc(M.card.title)}</b>${M.card.small ? `<small>${esc(M.card.small)}</small>` : ""}`;
      const acts = div("now-b", c);
      M.card.acts.forEach((a, k) => {
        const b = btn("", acts, esc(a.label));
        b.type = "button"; b.tabIndex = -1; b.dataset.key = `now${k}`; b.dataset.label = a.label;
        b.setAttribute("role", "menuitem");
        b.addEventListener("click", (ev) => { ev.stopPropagation(); if (!a.stays) this.closeMenu(); a.fn(); });
      });
    }
    // the box: what you type finds anything, or is something for him to do
    if (M.find) {
      if (M.find.asks) div("mfq", inn).textContent = M.find.asks;
      this.find.placeholder = M.find.asks ? "Your answer" : "Type what you need";
      this.find.setAttribute("aria-label", M.find.asks || "Type what you need: find anything, or tell him what to do");
      this.find.setAttribute("aria-expanded", "false");
      this.find.removeAttribute("aria-activedescendant");
      inn.appendChild(this.findBox);
    }
    const body = this.menuBody = div("m-body", inn);
    body.id = "mfound";
    body.addEventListener("scroll", () => { if (body.classList.contains("found")) this.paintFade(body); });
    list(body, M.main);
    div("mline", body);
    const foot = div("mfoot", body);
    M.foot.forEach((r, k) => this.row(foot, r, `foot${k}`));
    this.placeMenu();
  }

  /** Write a note right here. Closing the menu keeps what you had. */
  private noteBox(to: HTMLElement, c: { text: string; typed: (v: string) => void; save: (v: string) => void }) {
    const f = document.createElement("form");
    f.className = "mnote";
    f.innerHTML = `<textarea aria-label="Your note" placeholder="Write it down"></textarea><div><small>Enter saves it</small><button type="submit">Save</button></div>`;
    to.appendChild(f);
    const t = f.querySelector("textarea")!;
    t.value = c.text;
    t.dataset.key = "note";
    f.onclick = (k) => k.stopPropagation();
    t.addEventListener("focus", () => this.pick("note"));
    t.addEventListener("input", () => c.typed(t.value));
    t.addEventListener("keydown", (k) => {
      if (k.isComposing) return k.stopPropagation(); // (Enter picks the word there)
      if (k.key === "Enter" && !k.shiftKey) { k.preventDefault(); k.stopPropagation(); return f.requestSubmit(); }
      // ↑ ↓ move through what you wrote, and leave the box at its ends; Tab and Esc are the menu's
      const out = k.key === "ArrowUp" ? t.selectionEnd === 0 : k.key === "ArrowDown" ? t.selectionStart === t.value.length : k.key === "Tab" || k.key === "Escape";
      if (!out) k.stopPropagation();
    });
    f.onsubmit = (s) => {
      s.preventDefault();
      const v = t.value.trim();
      if (!v) return t.focus();
      this.closeMenu();
      c.save(v);
    };
  }

  /** The last line of the lengths: your own, typed. */
  private minutes(to: HTMLElement, c: { value: number; fn: (min: number) => void }) {
    const f = document.createElement("form");
    f.className = "mlen";
    f.noValidate = true;
    f.innerHTML = `<label>Or <input type="text" inputmode="numeric" maxlength="8" aria-label="Your own length in minutes" placeholder="35"> minutes</label><button type="submit">Start</button>`;
    to.appendChild(f);
    const inp = f.querySelector("input")!;
    inp.dataset.key = "minutes";
    f.onclick = (k) => k.stopPropagation();
    inp.addEventListener("focus", () => this.pick("minutes"));
    // digits and ← → stay in the field; ↑ ↓ and Esc are the menu's
    inp.addEventListener("keydown", (k) => { if (!["ArrowUp", "ArrowDown", "Tab", "Escape"].includes(k.key)) k.stopPropagation(); });
    f.onsubmit = (s) => {
      s.preventDefault();
      const mins = parseDuration(inp.value);
      if (!durationInRange(mins, 1, 240)) {
        inp.focus();
        f.querySelector("small")?.remove();
        const w = document.createElement("small"); w.setAttribute("role", "alert"); w.textContent = "1 to 240 minutes"; f.appendChild(w);
        return;
      }
      this.closeMenu();
      c.fn(Math.round(mins));
    };
  }

  private paintFade(el: HTMLElement) {
    const fade = scrollFade(el.scrollTop, el.clientHeight, el.scrollHeight);
    el.classList.add("fade-scroll");
    el.style.setProperty("--fade-t", `${fade.top}px`);
    el.style.setProperty("--fade-b", `${fade.bottom}px`);
  }

  // ---- where it goes

  /** his window is the whole screen (Smooth movement), not just his own box */
  private winWide() { return this.b.world.winRect.w > W * this.b.world.scale * 1.5; }
  /** how many quick buttons are up, and the space they take beside him (rig px) */
  chipsWide() { return [...this.chipEls.values()].some((c) => c.classList.contains("show")) && !this.chipBox?.classList.contains("flip") ? Overlay.CHIP * this.uiZoom() + 8 : 0; }

  /** Part of the window that's actually on screen and not under the taskbar (rig px). */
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

  /** The menu stays full size when the buddy is made smaller (Settings → Size): at 80%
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

  /** Half his width around his centre (hair and arms). */
  private static readonly BODY_HALF = 92;
  /** a quick button's size on screen (px): comfortably clickable */
  private static readonly CHIP = 32;
  /** From his middle to the menu's edge: half his head, a small gap, and the tail that points at him. */
  private static readonly REACH = 122;
  /** the tail's tip is this far above the menu's bottom edge, when nothing is in the way */
  private static readonly TAIL_UP = 110;
  /** Which side of him the menu opened on (null: over him, there was no room beside him). */
  menuSide: "right" | "left" | null = null;

  /** Beside him, like something he's saying: on his right, or his left when the right side has no room, its
   *  tail at his face, kept on screen. With no room on either side (his window is only his own box: Smooth
   *  movement off, or crossing screens) it goes over him, without a tail. */
  private placeMenu() {
    const m = this.menu, v = this.visibleArea(), z = this.fitZoom(m.offsetWidth, 0, v);
    m.style.setProperty("--mz", String(z));
    this.menuIn.style.maxHeight = `${Math.round((v.y1 - v.y0) / z - (m.offsetHeight - this.menuIn.offsetHeight))}px`;
    // on screen it's z times its layout size, scaled about the point it grows from
    const mw = m.offsetWidth * z, mh = m.offsetHeight * z;
    const bx = CX + this.b.pose.x, headY = HIP_Y + NECK + FACE; // (where his face is once he stands still, not mid-hop)
    const right = bx + Overlay.REACH, left = bx - Overlay.REACH;
    // (once it's open it keeps its side: a screen of another height doesn't jump across him)
    this.menuSide = right + mw <= v.x1 ? "right" : left - mw >= v.x0 ? "left" : null;
    let L: number, T: number, ax: number, ay: number;
    if (this.menuSide) {
      this.menuFoot ||= Math.min(v.y1, headY + Overlay.TAIL_UP * z);
      L = this.menuSide === "right" ? right : left - mw;
      T = Math.min(v.y1 - mh, Math.max(v.y0, this.menuFoot - mh));
      ax = this.menuSide === "right" ? L : L + mw; // grows out of its tail
      ay = Math.min(T + mh - 28 * z, Math.max(T + 28 * z, headY));
    } else {
      L = Math.min(v.x1 - mw, Math.max(v.x0, this.anchor.x - mw / 2));
      T = Math.min(v.y1 - mh, Math.max(v.y0, this.anchor.y - 28));
      ax = this.anchor.x; ay = this.anchor.y;
    }
    const ox = (ax - L) / z, oy = (ay - T) / z;
    m.style.left = `${Math.round(L - ox * (1 - z))}px`;
    m.style.top = `${Math.round(T - oy * (1 - z))}px`;
    m.style.transformOrigin = `${Math.round(ox)}px ${Math.round(oy)}px`;
    m.dataset.side = this.menuSide ?? "";
    m.style.setProperty("--tail", `${Math.round(oy)}px`);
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

/** One line of the menu, in plain words. */
export interface MenuRow {
  label: string;
  fn: () => void;
  /** what he does while you point at it (buddy/anims/poses.ts) */
  pose?: PoseId;
  /** a second line, for what the first can't say */
  small?: string;
  /** a word on the right: "last time", a count */
  value?: string;
  /** a small button in the line: another length, Stop */
  btn?: { label: string; aria: string; fn?: () => void; opens?: string };
  /** a switch: On or Off, and the menu stays open */
  on?: boolean;
  /** it opens this screen of the menu, instead of doing something */
  opens?: string;
  /** the menu stays open */
  stays?: boolean;
  /** other words people type for it */
  words?: string;
  /** it only tells you something */
  info?: boolean;
  /** it's one of the things waiting for you */
  waits?: boolean;
}
export interface MenuHead { head: string }
export interface MenuModel {
  /** what he does when you point at nothing (focusing with you, say) */
  rest?: PoseId;
  /** at the top, only while something is happening right now: a call, a meeting about to start */
  card?: { title: string; small?: string; acts: { label: string; fn: () => void; stays?: boolean }[] };
  /** the box you type in: what fits (`rows`), told of every change (`typed`), and his question that's still open (`asks`) */
  find?: { rows: (v: string, menu: MenuModel) => MenuRow[]; typed: (v: string) => void; asks?: string };
  main: (MenuRow | "line")[];
  foot: MenuRow[];
  /** `minutes`: a last line for a length of your own. `note`: a box to write in, above the lines */
  screens: Record<string, { title: string; rows: (MenuRow | MenuHead)[]; minutes?: { value: number; fn: (min: number) => void }; note?: { text: string; typed: (v: string) => void; save: (v: string) => void } }>;
  /** not in the menu, but found by typing */
  also: MenuRow[];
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
