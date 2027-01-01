// The living core: frame loop, action playback with blending, and the always-on
// "alive" layers (breathing, blinking, looking, facing).
import { FRAME_FPS as FPS, frameTier, type Fps } from "./frame-budget.ts";
import { physicalCharacterRect, type CharacterRect } from "../shared/character-geometry.ts";
import { characterStateForAction, CHARACTER_STATE_LABELS, type CharacterState } from "../shared/character-state.ts";
import { invoke } from "@tauri-apps/api/core";
import { Rig } from "./rig";
import { SpriteView } from "./sprite";
import type { LookCfg } from "../shared/look";
import type { CharacterPack } from "../shared/characters";
import { isCastId } from "./cast";
import { Fx } from "./fx";
import { World } from "./world";
import { Mood } from "./mood";
import { still } from "../shared/stillness";
import { basePose, blendPose, copyPose, easeInOut, rand, Spring, clamp, Inertializer, INERT_KEYS as INERT_CHANNELS, type Pose } from "./pose";

export type { Fps } from "./frame-budget.ts";

export interface SayOpts {
  /** an answer to something you just said: it may cover a bubble with buttons, which comes back after */
  over?: boolean;
  ms?: number;                     // auto-hide after; 0 = stay until dismissed
  thought?: boolean;               // cloud-style thought bubble
  /** the words are still coming in (Overlay.write) */
  live?: boolean;
  /** One without `fn` only closes the bubble. The × does that already, so it's drawn only when it is the
   *  one thing to press ("Got it", primary).
   *  `num`: 1–9 picks it while the bubble has the keyboard. For choices only, never for allowing something. */
  buttons?: { label: string; fn?: () => void; primary?: boolean; num?: number; answer?: "yes" | "no" }[];
  /** You closed it with the × without choosing: what that means here (never the risky answer). */
  onClose?: () => void;
  html?: boolean;
  key?: string;                    // which suggestion this is (for dismiss tracking)
  /** How much it matters, for bubbles with buttons (see PRIO in ui/overlay.ts). A bubble with buttons
   *  only takes the place of one that matters as much or less; the one it moves aside comes back after. */
  prio?: number;
  /** Runs each time the bubble is put on screen, with the bubble: wire up rows and sliders here, not
   *  after say(), so a bubble that waited its turn (or came back) still works. */
  onShow?: (el: HTMLElement) => void;
  /** Runs when it leaves the screen, whichever way (a button, a click, its time, another bubble). */
  onHide?: () => void;
  /** Don't bring it back if something more important takes its place (a list you opened yourself). */
  once?: boolean;
  /** The bubble you just answered folds into this one line for a second (ui.fold), and lets clicks through. */
  fold?: boolean;
  /** What it's called when it folds to a small tab because you haven't answered ("Claude asks"). */
  tab?: string;
}

export interface Action {
  name: string;
  characterState?: CharacterState | (() => CharacterState);
  /** seconds; Infinity = until finished by update() returning true or interrupted */
  dur: number;
  fps?: Fps;
  priority?: number;          // higher interrupts lower; default 1
  blend?: number;             // blend-in seconds
  noLook?: boolean;           // action drives eyes itself
  noBlink?: boolean;
  lookWeight?: number;        // 0..1 how much cursor-look applies
  scene?: string;             // scene prop (laptop/box/sign)
  enter?(b: Buddy): void;
  update(b: Buddy, t: number, dt: number, p: Pose): boolean | void;
  exit?(b: Buddy): void;
}

export type ActionFactory = (args?: any) => Action;

interface Running { a: Action; t: number; resolve: (ok: boolean) => void; }

// Divisors of 60 Hz, so frames are evenly spaced on a 60 Hz display (40 and 24 weren't).


export class Buddy {
  rig: Rig;
  sprite: SpriteView;
  fx: Fx;
  world = new World();
  pose = basePose();         // final output
  private target = basePose();
  private from = basePose();
  private blendT = 1;
  private blendDur = 0.22;
  private inert = new Inertializer();
  private inertStart = false;
  private lastCharacterState: CharacterState | null = null;
  private cur: Running | null = null;
  private registry: Record<string, ActionFactory> = {};
  private lastFrame = 0;
  private timer = 0;
  private running = false;
  private boilAcc = 0;
  time = 0;

  // alive layers
  facing = 1;
  private faceCur = 1;
  private blinkIn = 2;
  private blinkT = -1;
  private blinkShut = false;
  private doubleBlink = false;
  // Gaze order: the eyes dart and hold (critically damped, ~0.1 s), the head follows on a softer
  // critically damped spring and arrives well after them (~0.5 s), never overshooting.
  private lookX = new Spring(0, 36, 12);
  private lookY = new Spring(0, 36, 12);
  private pupX = new Spring(0, 1100, 66);
  private pupY = new Spring(0, 1100, 66);
  private cursor = { x: 0, y: 0, moved: 0 };
  /** last cursor position in screen physical px (the window moves as he walks, so local coords go stale) */
  private cursorScreen = { x: -1e6, y: -1e6 };
  private overUntil = 0;
  private saccade = { x: 0, y: 0, next: 0 };
  private micro = { x: 0, y: 0, next: 0 };
  /** externally forced look target in window px (e.g. at a prop), or null */
  lookAt: { x: number; y: number } | null = null;
  hat = "";                  // persistent accessory from settings/context
  mood = new Mood();
  musicOn = false;           // something is playing: bob along while idle
  /** The menu is open: he holds still ("menuHold") and refuses every other action, forced or not,
   *  and stop() can't knock him out of it. Set by the overlay; one rule here instead of a check in
   *  every caller (a forced "shh", a reminder or a focus phase used to start him moving mid-menu). */
  held = false;
  /** A bubble with buttons is up (App updates, a reminder…): the bubble rides on his head, so he
   *  doesn't set off anywhere until it's answered, or the buttons slide away from under your cursor.
   *  Unlike `held` he still reacts, gets dragged and falls; he just doesn't go places. */
  private stayFor = new Set<"bubble" | "agents" | "window">(); // (or the agents list is open: the same goes for it)
  private static readonly MOVES = new Set(["walk", "jumpTo", "peek", "pounce", "nudge", "rocket", "dvd", "zoomies", "ninja"]);
  /** showing off: with less motion, only when you ask for it yourself (forced) */
  private static readonly SHOWY = new Set(["dance", "rocket", "dvd", "zoomies", "ninja", "headspin", "fireworks"]);
  get stayingPut() { return this.stayFor.size > 0; }
  stayPut(on: boolean, who: "bubble" | "agents" | "window" = "bubble") {
    if (on) this.stayFor.add(who); else this.stayFor.delete(who);
    if (on && ["walk", "run", "peek"].includes(this.actionName)) this.stop(); // stop where he is (a jump lands first)
  }
  silent = false;           // play reactions without their speech bubble
  sayKey = "";               // suggestion key attached to bubbles from the current reaction
  dragging = false;
  hidden = false;
  /** he's in his own window just now (ui/inwindow.ts): not to be seen, petted or clicked here */
  inWindow = false;
  forceFps: Fps | null = null;
  onFrame?: (dt: number) => void;
  /** the outline while he listens (aura.ts): drawn every frame, at full speed, for as long as it's set */
  glow?: (dt: number) => void;
  /** a quiet countdown beside his head (the 20 seconds of an eye break): 0–1 left, null when it's over */
  count?: (left: number | null, secs: number) => void;
  /** speech bubble hook, wired up by the UI layer */
  say?: (text: string, opts?: SayOpts) => void;
  /** while > time, the mouth lip-syncs (a speech bubble is up) */
  talkUntil = 0;
  talk(text: string) { this.talkUntil = this.time + Math.min(4, 0.5 + text.replace(/<[^>]*>/g, "").length * 0.05); }

  /** your keystrokes, as taps: each one makes a hand come down (alternating) */
  keyAt = -1e9;              // buddy time of the last keystroke batch
  tapL = 0; tapR = 0;        // 1 = finger just hit the key, decays to 0
  private keyQ = 0;
  private tapGap = 0;
  private tapSide = false;
  onKeys(n: number) { this.keyAt = this.time; this.keyQ = Math.min(6, this.keyQ + n); this.wake(); }
  flow = false;              // you've been typing steadily for a while (set by the brain)
  /** you typed within the last `s` seconds */
  typedWithin(s: number) { return this.time - this.keyAt < s; }

  constructor(private host: HTMLElement) {
    this.rig = new Rig(host);
    this.sprite = new SpriteView(host);
    this.fx = new Fx(this.rig.fx);
  }

  /** Custom skin overlay / default hat / accessory. Markup must already be sanitised. */
  setSkinLayers(layers: { overlay?: string; hat?: string; accessory?: string }) {
    this.rig.setSkinLayers(layers);
  }

  setLook(look: LookCfg | unknown) {
    this.rig.setLook(look);
  }

  setCharacter(pack: CharacterPack | null) {
    if (pack && isCastId(pack.id)) {
      this.sprite.setPack(null);
      this.rig.svg.style.display = "";
      this.rig.setCast(pack.id);
      return;
    }
    this.rig.setCast(null);
    this.sprite.setPack(pack);
    this.rig.svg.style.display = pack ? "none" : "";
  }

  register(name: string, f: ActionFactory) { this.registry[name] = f; }
  has(name: string) { return !!this.registry[name]; }
  /** One of his actions, not started: for another one that plays it its own way (anims/poses.ts). */
  make(name: string, args?: any): Action | null { return this.registry[name]?.(args) ?? null; }
  get actionName() { return this.cur?.a.name ?? ""; }
  get characterState(): CharacterState {
    const explicit = this.cur?.a.characterState;
    if (explicit) return typeof explicit === "function" ? explicit() : explicit;
    return characterStateForAction({ action: this.actionName, walking: Math.abs(this.world.vx) > 20 });
  }
  get priority() { return this.cur?.a.priority ?? 0; }

  /** Play an action. Resolves true when it completes, false if interrupted/refused. */
  play(name: string, args?: any, opts: { force?: boolean } = {}): Promise<boolean> {
    const f = this.registry[name];
    if (!f) return Promise.resolve(false);
    if (this.held && name !== "menuHold") return Promise.resolve(false);
    if (this.stayingPut && Buddy.MOVES.has(name)) return Promise.resolve(false);
    if (!opts.force && Buddy.SHOWY.has(name) && still()) return Promise.resolve(false);
    const a = f(args);
    a.name ||= name;
    const pr = a.priority ?? 1;
    if (this.cur && !opts.force && pr < (this.cur.a.priority ?? 1)) return Promise.resolve(false);
    return new Promise((resolve) => {
      if (this.cur) {
        const old = this.cur;
        this.cur = null;
        old.a.exit?.(this);
        old.resolve(false);
      }
      copyPose(this.from, this.pose);
      this.inertStart = true;
      this.blendT = 0;
      this.blendDur = a.blend ?? 0.22;
      this.rig.setScene(a.scene ?? "");
      this.cur = { a, t: 0, resolve };
      a.enter?.(this);
      this.wake();
    });
  }

  /** Resolves when the currently running action ends (completes or is interrupted). */
  whenDone(): Promise<void> {
    const c = this.cur;
    if (!c) return Promise.resolve();
    return new Promise((res) => {
      const prev = c.resolve;
      c.resolve = (ok) => { prev(ok); res(); };
    });
  }

  stop() {
    if (!this.cur) return;
    if (this.held && this.cur.a.name === "menuHold") return;
    const c = this.cur;
    this.cur = null;
    c.a.exit?.(this);
    c.resolve(false);
    if (!this.cur) this.easeOut(); // nothing took over in exit/resolve: ease back to standing
  }

  /** An action ended with nothing new after it: ease into the plain standing pose the same way a
   *  new action eases in (it used to snap there in a single frame). */
  private easeOut() {
    this.rig.setScene(""); // put the laptop / box / jetpack away; whatever plays next brings its own
    copyPose(this.from, this.pose);
    this.blendT = 0;
    this.blendDur = 0.3;
    this.inertStart = true;
  }

  setCursor(x: number, y: number) {
    // screen physical -> window css
    this.cursorScreen.x = x; this.cursorScreen.y = y;
    const o = this.world.windowOrigin();
    const s = this.world.scale;
    const nx = (x - o.x) / s, ny = (y - o.y) / s;
    if (Math.abs(nx - this.cursor.x) + Math.abs(ny - this.cursor.y) > 2) this.cursor.moved = this.time;
    this.cursor.x = nx;
    this.cursor.y = ny;
  }

  get cursorLocal() { return this.cursor; }
  /** The mouse pointer on the screen, physical px. */
  get pointer() { return this.cursorScreen; }

  /** The mouse pointer is on him (his hit box), or left it less than 0.4 s ago. */
  cursorOver(): boolean {
    if (this.inWindow) return false;
    const o = this.world.windowOrigin(), s = this.world.scale;
    const x = (this.cursorScreen.x - o.x) / s, y = (this.cursorScreen.y - o.y) / s;
    const b = this.sprite.active ? this.sprite.bbox(this.pose) : this.rig.bbox(this.pose);
    if (this.sprite.active ? this.sprite.contains(this.pose, { x, y }) : x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h) this.overUntil = this.time + 0.4;
    return this.time < this.overUntil;
  }

  start() {
    if (this.running) return; // one loop only
    this.running = true;
    this.lastFrame = performance.now();
    this.schedule();
  }

  setHidden(h: boolean) {
    this.hidden = h;
    if (!h) this.wake();
  }

  /** Make sure the loop is ticking — after idle throttling *or* after being hidden. While hidden the
   *  loop stops completely (no frame queued), so un-hiding must start it again from scratch; before,
   *  it only restarted when a timer was pending and the buddy stayed frozen on his last frame. */
  private queued = false; // a timer or rAF frame is on its way
  wake() {
    if (!this.running || this.hidden) return;
    // Inside a frame (an action starting another, e.g. a jump's end starting the landing): that
    // frame schedules the next one itself, at the right speed. Scheduling here too started a
    // second animation loop that never stopped: frames ran twice per refresh from then on.
    if (this.inFrame) return;
    if (this.timer) { clearTimeout(this.timer); this.timer = 0; this.queued = false; }
    if (!this.queued) { this.lastFrame = performance.now(); this.schedule(true); }
  }
  private inFrame = false;

  private fpsNow(): Fps {
    if (this.forceFps) return this.forceFps;
    return frameTier({ action: this.cur?.a.fps ?? "idle", urgent: this.dragging || Boolean(this.glow) || this.world.surface.kind === "air", blending: this.blendT < 1, fastEffects: this.fx.needsMidFrame });
  }

  /** Display refresh interval (ms), learned from back-to-back frames. 60 Hz until measured. */
  private vsync = 1000 / 60;
  private forceNext = false;

  /** Frames always land on a display refresh (rAF). Below 60 fps a timer sleeps until about one
   *  refresh before the next frame is due, then rAF picks the right refresh. Tiers divide 60 Hz
   *  evenly (60/30/20/10), so every frame gets the same spacing: no 33-50-33 stutter. */
  private schedule(now = false) {
    if (!this.running || this.hidden) return;
    this.queued = true;
    const fps = FPS[this.fpsNow()];
    if (fps >= 60 || now) { this.forceNext = now; requestAnimationFrame(this.frame); return; }
    const wait = 1000 / fps - (performance.now() - this.lastFrame) - this.vsync * 0.75;
    if (wait <= 1) requestAnimationFrame(this.frame);
    else this.timer = window.setTimeout(() => { this.timer = 0; requestAnimationFrame(this.frame); }, wait);
  }

  private frame = (now: number) => {
    if (!this.running || this.hidden) { this.queued = false; return; }
    const since = now - this.lastFrame;
    if (since > 4 && since < 25) this.vsync += (since - this.vsync) * 0.1; // only back-to-back frames teach the rate
    // Woke a refresh early (timer jitter): wait for the next one rather than tick unevenly.
    const fps = FPS[this.fpsNow()];
    if (!this.forceNext && fps < 60 && since < 1000 / fps - this.vsync * 0.5) { requestAnimationFrame(this.frame); return; }
    this.forceNext = false;
    this.queued = false;
    const dt = clamp((now - this.lastFrame) / 1000, 0.001, 0.1);
    const interval = now - this.lastFrame;
    this.lastFrame = now;
    this.time += dt;
    const t0 = this.probe ? performance.now() : 0;
    this.inFrame = true;
    try { this.tick(dt); } finally { this.inFrame = false; }
    this.probe?.(interval, performance.now() - t0, FPS[this.fpsNow()]);
    this.schedule();
  };

  private ledge = -1;
  private breathPh = 0;
  private breathRate = 1;
  private tracking = false;
  /** Blink on the next frame if one isn't already under way (gaze shifts, mostly). */
  private blinkSoon() { if (this.blinkT < 0 && Math.random() < 0.7) this.blinkIn = 0; }
  /** Blink on the next frame (actions that turn his head call this as the turn starts). */
  blinkNow() { if (this.blinkT < 0) this.blinkIn = 0; }

  /** Dev-only frame probe (scripts/bench.mjs): interval since the last frame, this frame's cost
   *  (ms), and the tier's target fps. Unset in the app, so it costs nothing there. */
  probe?: (intervalMs: number, costMs: number, targetFps: number) => void;

  private tick(dt: number) {
    const p = this.target;
    copyPose(p, BASE);
    p.hat = this.hat;
    // room for his legs below the floor line? Eased, so a taskbar sliding away under him while he sits
    // folds his legs in rather than cutting them off
    const ledge = this.world.roomBelow() >= LEDGE_ROOM ? 1 : 0;
    this.ledge = this.ledge < 0 ? ledge : clamp(this.ledge + Math.sign(ledge - this.ledge) * dt * 4, 0, 1);
    p.ledge = this.ledge;

    // facing turns smoothly through 0 (looks like a quick body turn)
    const dir = Math.sign(this.facing - this.faceCur);
    this.faceCur = dir ? clamp(this.faceCur + dir * dt * 9, -1, 1) : this.faceCur;
    if (Math.abs(this.facing - this.faceCur) < 0.01) this.faceCur = this.facing;
    p.face = this.faceCur;

    // keystroke taps: spaced out a little so a burst reads as rhythm, not a blur
    const decay = Math.exp(-dt * 16);
    this.tapL *= decay; this.tapR *= decay;
    this.tapGap -= dt;
    if (this.keyQ > 0 && this.tapGap <= 0) {
      this.keyQ--; this.tapGap = 0.07;
      this.tapSide = !this.tapSide;
      if (this.tapSide) this.tapL = 1; else this.tapR = 1;
    }

    const c = this.cur;
    if (c) {
      c.t += dt;
      const done = c.a.update(this, c.t, dt, p) === true || c.t >= c.a.dur;
      if (done && this.cur === c) {
        this.cur = null;
        c.a.exit?.(this);
        c.resolve(true);
        // Ease out from what was on screen last frame: an action that's done often returns before
        // posing this frame (walk does), so this frame's pose can't be trusted. Whatever plays next
        // (the awaiting code runs before the next frame) takes over the transition from here.
        if (!this.cur) this.easeOut(); // (an action played from exit() already set up its own transition)
      }
    }
    const switched = !!c && this.cur !== c;
    const a = c?.a;

    // mood colours calm behaviour; music makes it bob along
    this.mood.update(dt, a?.name === "sleep");
    const calmAction = !a || (a.priority ?? 1) <= 1;
    if (calmAction && a?.name !== "sleep") {
      this.mood.apply(p, this.time);
      if (this.musicOn && !still() && a?.name !== "music" && a?.name !== "walk" && a?.name !== "dance") {
        const beat = this.time * Math.PI * 2 * 1.9;
        p.head += Math.sin(beat) * 3.2;
        p.headY += Math.abs(Math.sin(beat)) * 1.2;
        p.lR2 += Math.max(0, Math.sin(beat)) * 12; // foot tap
      }
    }

    // breathing: a real breath isn't a sine. The inhale is quicker than the exhale, then there's a
    // short rest before the next one. The chest leads; the shoulders and then the head follow a
    // beat behind (overlap). Each breath picks a slightly different pace (±15 %), so it never ticks
    // like a metronome.
    const T = this.time;
    const prevPh = this.breathPh;
    this.breathPh += dt * 2.1 * this.breathRate;
    if (Math.floor(this.breathPh / (Math.PI * 2)) !== Math.floor(prevPh / (Math.PI * 2))) this.breathRate = rand(0.85, 1.15);
    const br = breath(this.breathPh), brS = breath(this.breathPh - 0.35), brH = breath(this.breathPh - 0.7);
    p.sy *= 1 + br * 0.014;
    p.sx *= 1 - br * 0.006;
    p.headY += brH * 1.3;
    p.aL1 += brS * 2; p.aR1 += brS * 2.4;

    // organic drift: sums of incommensurate sines never visibly loop, so even a
    // standing buddy is always subtly shifting (head tilt, lean, weight)
    const calm = a?.noLook ? 0.5 : 1;
    p.head += (Math.sin(T * 0.37) + Math.sin(T * 0.91 + 1.3) * 0.6) * 1.7 * calm;
    p.torso += Math.sin(T * 0.53 + 2.1) * 0.9 * calm;
    p.headX += Math.sin(T * 0.29 + 0.7) * 1.1 * calm;
    p.rot += Math.sin(T * 0.23 + 4) * 0.6 * calm;

    // blinking (with occasional double blinks)
    if (!a?.noBlink) {
      this.blinkIn -= dt;
      // (not in the middle of a wide-eyed moment, a jump say; he blinks right after it)
      if (this.blinkIn <= 0 && this.blinkT < 0 && (p.eyeMode !== "wide" || this.blinkIn < -3)) { this.blinkT = 0; this.doubleBlink = Math.random() < 0.2; }
      if (this.blinkT >= 0) {
        // A blink is lopsided (Disney Research, "Modeling and Animating Eye Blinks"): the lid drops
        // fast, stays shut a moment and opens more slowly. Always fully shut on at least one drawn
        // frame: at the 10 fps idle rate a timed blink could skip from half-shut to half-open.
        this.blinkT += dt;
        let open: number;
        if (!this.blinkShut) {
          if (this.blinkT >= BLINK_CLOSE) { this.blinkShut = true; this.blinkT = BLINK_CLOSE; open = 0; }
          else { const k = this.blinkT / BLINK_CLOSE; open = 1 - k * k; }
        } else {
          const k = (this.blinkT - BLINK_CLOSE - BLINK_HOLD) / BLINK_OPEN;
          open = k <= 0 ? 0 : 1 - Math.pow(1 - Math.min(1, k), 2.4);
          if (k >= 1) {
            this.blinkShut = false;
            if (this.doubleBlink) { this.doubleBlink = false; this.blinkT = 0; }
            else { this.blinkT = -1; this.blinkIn = blinkGap(); }
          }
        }
        p.eyes *= open;
      }
    }

    // looking: cursor if it's been moving recently, otherwise idle saccades
    if (!a?.noLook) {
      const w = a?.lookWeight ?? 1;
      const hc = this.rig.headCenter(p);
      let tx: number, ty: number;
      if (this.lookAt) { tx = this.lookAt.x - hc.x; ty = this.lookAt.y - hc.y; }
      else if (this.time - this.cursor.moved < 5) {
        tx = this.cursor.x - hc.x; ty = this.cursor.y - hc.y;
        if (!this.tracking) { this.tracking = true; this.blinkSoon(); } // eyes snap to the cursor: blink
      }
      else {
        if (this.time > this.saccade.next) {
          const old = this.saccade;
          this.saccade = { x: rand(-160, 160), y: rand(-60, 80), next: this.time + rand(1.2, 4) };
          if (Math.hypot(this.saccade.x - old.x, this.saccade.y - old.y) > 150) this.blinkSoon();
        }
        tx = this.saccade.x; ty = this.saccade.y;
        this.tracking = false;
      }
      const fs = Math.sign(this.faceCur || 1);
      const lx = clamp(tx / 360, -1, 1) * 0.7 * fs, ly = clamp(ty / 300, -1, 1) * 0.6;
      p.lookX += this.lookX.step(lx * w, dt);
      p.lookY += this.lookY.step(ly * w, dt);
      // micro-saccades: tiny gaze jitter every 0.3-2s (static eyes read as "dead")
      if (this.time > this.micro.next) {
        this.micro = { x: rand(-0.12, 0.12), y: rand(-0.1, 0.1), next: this.time + rand(0.3, 2) };
      }
      p.pupilX += this.pupX.step(clamp((tx / 140) * fs, -1, 1) * w + this.micro.x, dt);
      p.pupilY += this.pupY.step(clamp(ty / 140, -1, 1) * w + this.micro.y, dt);
      p.head += this.lookX.x * 4;
    }

    // eyelids follow vertical gaze: lids drop when looking down, open a touch when looking up
    if (p.eyeMode === "normal") p.eyes *= clamp(1 - Math.max(0, p.pupilY) * 0.28 + Math.max(0, -p.pupilY) * 0.06, 0.6, 1.06);

    // into a new action: limbs carry their momentum (inertialization); the few channels it skips
    // (eye openness, blush) and the on/off ones (eye mode, mouth, props) cross-fade as before
    //
    // An action that ended or handed over during this very frame leaves its own pose in `p`, not the
    // next one's: starting the transition from it measured an offset of nothing, and he snapped into
    // the new pose a frame later. So what's on screen stays for this frame and the transition starts
    // on the next one.
    if (!switched) {
      if (this.inertStart) {
        this.inertStart = false;
        this.inert.start(this.pose, p, this.blendDur / 3);
      }
      if (this.blendT < 1) {
        this.blendT = Math.min(1, this.blendT + dt / this.blendDur);
        blendPose(this.pose, this.from, p, easeInOut(this.blendT));
        for (const k of INERT_CHANNELS) (this.pose as any)[k] = p[k];
      } else copyPose(this.pose, p);
      this.inert.apply(this.pose, dt);
      this.inert.track(this.pose, dt);
    }

    this.rig.talking = this.time < this.talkUntil;
    this.rig.render(this.pose, dt);
    const state = this.characterState;
    if (state !== this.lastCharacterState) {
      this.lastCharacterState = state; this.host.dataset.characterState = state; this.host.title = CHARACTER_STATE_LABELS[state];
      this.rig.svg.setAttribute("role", "img"); this.rig.svg.setAttribute("aria-label", CHARACTER_STATE_LABELS[state]);
    }
    if (this.sprite.active) this.sprite.render(this.pose, state);
    this.glow?.(dt);
    this.fx.update(dt);

    this.boilAcc += dt;
    if (this.boilAcc > 0.13) { this.boilAcc = 0; this.rig.boilStep(); }

    this.onFrame?.(dt);
  }

  /** Window-local CSS px → for effects positioned on the character. */
  headPos() { return this.rig.headCenter(this.pose); }
  /** His hand (`out` px further along the forearm: the tip of what he's holding). */
  handPos(side: "L" | "R", out = 0) { return this.rig.handPos(this.pose, side === "L" ? 0 : 1, out); }
  /** Where a "!" or "?" goes: beside his hair, never on it. */
  markPos() { const h = this.headPos(); return { x: h.x + 92, y: h.y - 78 }; }

  /** Send the current hit box (screen physical) to Rust for click-through. */
  private lastHit = "";
  private lastHitAt = 0;
  /** Resent every second even when unchanged: Rust lets clicks through if it stops hearing from us. */
  syncHitbox(extra: { x: number; y: number; width: number; height: number }[] = [], lock = false) {
    const spriteRects = this.sprite.active ? this.sprite.hitRects(this.pose) : [];
    const b = this.sprite.active ? (spriteRects[0] ?? { x: 0, y: 0, w: 0, h: 0 }) : this.rig.bbox(this.pose);
    const o = this.world.windowOrigin();
    const s = this.world.scale;
    const physical = (rect: CharacterRect): CharacterRect => physicalCharacterRect({ rect, origin: o, scale: s });
    // Keep artwork strips and adjacent controls separate so empty space stays clickable.
    const additional = extra.map((rect: { x: number; y: number; width: number; height: number }): CharacterRect => physical({ x: rect.x, y: rect.y, w: rect.width, h: rect.height }));
    const hb = this.inWindow ? { x: 0, y: 0, w: 0, h: 0, more: [], lock: false }
      : { ...physical(b), more: [...spriteRects.slice(1).map(physical), ...additional], lock };
    const key = JSON.stringify(hb);
    const now = performance.now();
    if (key === this.lastHit && now - this.lastHitAt < 1000) return;
    this.lastHit = key;
    this.lastHitAt = now;
    invoke("set_hitbox", hb).catch(() => {});
  }
}

const BASE = basePose();
/** Rig px below the floor line that his dangling legs need. */
const LEDGE_ROOM = 30;

// Blink timing (s): ~2 frames shut-down, 1–2 held, ~4 opening at 30 fps.
const BLINK_CLOSE = 0.07, BLINK_HOLD = 0.05, BLINK_OPEN = 0.13;
/** Time to the next blink: mostly every 2–5 s, now and then a long stare, so there's no rhythm. */
const blinkGap = () => (Math.random() < 0.15 ? rand(5, 8) : rand(1.6, 4.8));

/** One breath over a 2π phase, -1..1: inhale over 38 %, exhale over 47 %, rest for 15 % at the bottom. */
function breath(ph: number) {
  const u = (((ph / (Math.PI * 2)) % 1) + 1) % 1;
  const v = u < 0.38 ? easeInOut(u / 0.38) : u < 0.85 ? 1 - easeInOut((u - 0.38) / 0.47) : 0;
  return v * 2 - 1;
}
