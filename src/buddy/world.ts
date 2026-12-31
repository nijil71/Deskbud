// The desktop as the buddy experiences it: monitors, the taskbar floor,
// window tops to stand on, gravity, and moving its own window around.
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, PhysicalPosition } from "@tauri-apps/api/window";
import { CX, GROUND, W, H } from "./rig";
import { monitorAt as findMonitor } from "./screens";

export interface Rect { x: number; y: number; w: number; h: number; }
export interface Monitor { bounds: Rect; work: Rect; scale: number; primary: boolean; }
export interface WinInfo { id: number; title: string; rect: Rect; pid: number; }

export type Surface =
  | { kind: "floor" }
  | { kind: "window"; id: number; title: string; x0: number; x1: number }
  | { kind: "air" };

const appWin = getCurrentWindow();

/** Half his body's width in rig px, measured from the feet: the hair reaches about ±90. */
export const BODY_HALF = 92;
/** He never gets closer than this to the left or right end of a screen (screen px, at 100 %). */
export const EDGE_GAP = 10;

export class World {
  monitors: Monitor[] = [];
  /** Feet position in screen physical pixels. */
  fx = 0;
  fy = 0;
  vx = 0;
  vy = 0;
  surface: Surface = { kind: "floor" };
  /** buddy size multiplier from settings */
  size = 1;
  /** Pinned to one monitor (crossing screens): the window covers it, his floor and walking room
   *  are its own, and he's drawn at its scaling, even with his feet past its edge. That's how he
   *  walks *off* one screen and *onto* the next without ever straddling the two (mismatched
   *  scaling and floor heights made him look cut in half). */
  pin: Monitor | null = null;
  get scale() { return (this.pin?.scale || window.devicePixelRatio || 1) * this.size; }
  onLand?: (impact: number, surface: Surface) => void;
  onFall?: () => void;
  /** Floor moved under our feet (auto-hide taskbar slid in/out). Return true if handled with an animation. */
  onFloorShift?: (from: number, to: number) => boolean;
  taskbars: Rect[] = [];
  /** Screen rect (physical px) the OS window covers right now. */
  winRect = { x: NaN, y: NaN, w: 0, h: 0 };
  /** Smooth movement: the window covers the buddy's monitor and he moves *inside* it with a
   *  sub-pixel CSS transform, so walking never moves the OS window (see applyPosition). */
  stageMode = false;
  /** Where the buddy's 280×400 box sits inside the window, CSS px. main.ts turns it into a transform. */
  onStageOffset?: (x: number, y: number) => void;
  /** true while the window is being resized to a new mode (hide him), false when it's done */
  onWindowSwitch?: (busy: boolean) => void;
  private stageOff = { x: NaN, y: NaN };
  private switching = 0;
  private platforms: WinInfo[] = [];
  private windowPoll = 0;

  async init() {
    // Windows can say there's no screen for a moment (waking up, signing in from afar): ask again
    for (let i = 0; i < 5 && !this.monitors.length; i++) {
      if (i) await new Promise((r) => setTimeout(r, 400));
      await this.refreshMonitors();
    }
    const m = this.monitors.find((m) => m.primary) ?? this.monitorAt(0, 0);
    this.fx = m.work.x + m.work.w - 220 * this.scale;
    this.fy = m.work.y + m.work.h;
    this.applyPosition(true);
    setInterval(() => this.refreshMonitors(), 30_000);
  }

  async refreshMonitors() {
    try {
      const now = await invoke<Monitor[]>("get_monitors");
      if (now.length) this.monitors = now;
      this.taskbars = await invoke<Rect[]>("get_taskbars");
    } catch { /* keep previous */ }
  }

  monitorAt(x: number, y = this.fy - 5): Monitor {
    return findMonitor(this.monitors, x, y) ?? { bounds: { x: 0, y: 0, w: 1920, h: 1080 }, work: { x: 0, y: 0, w: 1920, h: 1040 }, scale: 1, primary: true };
  }

  /** While walking to another screen: the screen we're heading to (widens range()). */
  crossTo: Monitor | null = null;

  floorY(x = this.fx) {
    const m = this.pin ?? this.monitorAt(x);
    let f = m.work.y + m.work.h;
    // An auto-hide taskbar isn't part of the work area; while it's up, stand on it. It counts as
    // fully up as soon as it starts sliding in (its top will be the screen bottom minus its height)
    // and as gone only once it's fully hidden: aiming at where it is mid-slide landed him 40 px
    // behind it, and following it down frame by frame would make him sink with it.
    const bottom = m.bounds.y + m.bounds.h;
    for (const t of this.taskbars) {
      const atBottom = t.y + t.h >= bottom - 2 && t.y > m.bounds.y + m.bounds.h / 2;
      if (atBottom && x >= t.x && x <= t.x + t.w && t.y < bottom - 8) f = Math.min(f, bottom - t.h);
    }
    return f;
  }

  /** Rig px of screen left under his feet. On a taskbar or a window's top edge there's room for legs to
   *  dangle; with an auto-hide taskbar the floor is the very bottom of the screen and there's none. */
  roomBelow() {
    const m = (this.pin ?? this.monitorAt(this.fx)).bounds;
    return (m.y + m.h - this.fy) / this.scale;
  }

  /** How far his feet must stay from a screen's side so his whole body (hair ±90 rig px from the
   *  feet) stays EDGE_GAP screen px clear of it. */
  edgePad() { return BODY_HALF * this.scale + EDGE_GAP * (this.pin?.scale || window.devicePixelRatio || 1); }

  /** Horizontal walking range on the current surface (feet x, screen px). */
  range(): [number, number] {
    const pad = this.edgePad();
    if (this.surface.kind === "window") return [this.surface.x0 + 30 * this.scale, this.surface.x1 - 30 * this.scale];
    if (this.pin) { const b = this.pin.bounds; return [b.x - W * this.scale, b.x + b.w + W * this.scale]; } // may walk off its edges
    const w = this.monitorAt(this.fx).work;
    if (this.crossTo) {
      const d = this.crossTo.work;
      return [Math.min(w.x, d.x) + pad, Math.max(w.x + w.w, d.x + d.w) - pad];
    }
    return [w.x + pad, w.x + w.w - pad];
  }

  /** Put the buddy's feet at (fx, fy) on screen.
   *  - Stage mode, his body on one monitor: the window covers that monitor and stays put; the
   *    buddy moves inside it (fractional CSS px, drawn in the same frame as his pose). Smooth.
   *  - Otherwise (stage mode off, or straddling two monitors while crossing): the window hugs the
   *    buddy and moves with him in whole pixels, as it always did.
   *  Returns true when the OS window moved or changed size. */
  applyPosition(force = false) {
    const s = this.scale, dpr = window.devicePixelRatio || 1;
    const bx = this.fx - CX * s, by = this.fy - GROUND * s, bw = W * s, bh = H * s;
    const m = this.pin ?? (this.stageMode ? this.stageMonitor() : null);
    // 1 px short of the full monitor height: Windows mustn't mistake us for a fullscreen app
    const rect = m
      ? { x: m.bounds.x, y: m.bounds.y, w: m.bounds.w, h: m.bounds.h - 1 }
      : { x: Math.round(bx), y: Math.round(by), w: Math.round(bw), h: Math.round(bh) };
    const resized = rect.w !== this.winRect.w || rect.h !== this.winRect.h;
    const moved = force || resized || rect.x !== this.winRect.x || rect.y !== this.winRect.y;
    if (moved) {
      this.winRect = rect;
      if (resized) {
        // Switching between hugging him and covering the monitor: the window and his offset inside
        // it change together, but the resize lands a frame or two later. Hide him until it has,
        // or he'd flash in the wrong spot (e.g. the monitor's corner).
        this.switching++;
        this.onWindowSwitch?.(true);
        invoke("set_window_rect", rect).catch(() => {}).finally(() => {
          this.stageOff = { x: NaN, y: NaN };
          this.applyPosition();
          requestAnimationFrame(() => requestAnimationFrame(() => { if (--this.switching === 0) this.onWindowSwitch?.(false); }));
        });
      } else if (force) invoke("set_window_rect", rect).catch(() => {}); // re-assert size + place (repair), no hiding
      else appWin.setPosition(new PhysicalPosition(rect.x, rect.y)).catch(() => {});
    }
    const ox = m ? (bx - rect.x) / dpr : 0, oy = m ? (by - rect.y) / dpr : 0;
    if (force || ox !== this.stageOff.x || oy !== this.stageOff.y) {
      this.stageOff = { x: ox, y: oy };
      this.onStageOffset?.(ox, oy);
    }
    return moved;
  }

  /** The monitor his body is on (null while it straddles two). Not his whole box: that has empty margins,
   *  which hang off the screen whenever he stands at its edge, and in a window cut down to the box his
   *  bubbles, the agent list and the menu had no room there. Past an outer edge there's nothing to straddle.
   *  Above/below doesn't matter: the box has empty room under his feet that may hang past the
   *  bottom edge, and nothing of his is visible above the top edge anyway. */
  private stageMonitor(): Monitor | null {
    const inside = (x: number, m: Monitor) => x >= m.bounds.x && x <= m.bounds.x + m.bounds.w
      && this.fy >= m.bounds.y && this.fy <= m.bounds.y + m.bounds.h + 4;
    const m = this.monitors.find((k) => inside(this.fx, k));
    if (!m) return null;
    const half = BODY_HALF * this.scale;
    const over = [this.fx - half, this.fx + half].filter((x) => x < m.bounds.x || x > m.bounds.x + m.bounds.w);
    return over.some((x) => this.monitors.some((k) => k !== m && inside(x, k))) ? null : m;
  }

  windowOrigin() {
    return { x: this.fx - CX * this.scale, y: this.fy - GROUND * this.scale };
  }

  // ------------------------------------------------------------ physics

  launch(vx: number, vy: number) {
    this.vx = vx;
    this.vy = vy;
    this.surface = { kind: "air" };
    this.loadPlatforms();
  }

  async loadPlatforms() {
    try {
      this.platforms = await invoke<WinInfo[]>("get_windows");
    } catch { this.platforms = []; }
  }

  /** Is the top edge of window i visible at x (not covered by windows above it)? */
  private topVisible(list: WinInfo[], i: number, x: number) {
    const w = list[i];
    const y = w.rect.y + 2;
    for (let j = 0; j < i; j++) {
      const r = list[j].rect;
      if (x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h) return false;
    }
    return true;
  }

  /** Step physics while airborne; returns true while still in the air. */
  stepAir(dt: number): boolean {
    const s = this.scale;
    const g = 2400 * s;
    const prevY = this.fy;
    this.vy += g * dt;
    this.vx *= Math.pow(0.6, dt);
    this.fx += this.vx * dt;
    this.fy += this.vy * dt;

    // side walls: bounce off the outer edges of the whole desktop
    const xs = this.monitors.map((m) => m.bounds);
    const minX = Math.min(...xs.map((b) => b.x)) + this.edgePad();
    const maxX = Math.max(...xs.map((b) => b.x + b.w)) - this.edgePad();
    if (this.fx < minX) { this.fx = minX; this.vx = Math.abs(this.vx) * 0.5; }
    if (this.fx > maxX) { this.fx = maxX; this.vx = -Math.abs(this.vx) * 0.5; }
    const top = this.monitorAt(this.fx, Math.max(this.fy, 0)).bounds.y + 200 * s;
    if (this.fy < top && this.vy < 0) { this.vy *= -0.3; }

    if (this.vy > 0) {
      // window tops first (they're above the floor)
      for (let i = 0; i < this.platforms.length; i++) {
        const w = this.platforms[i];
        const py = w.rect.y;
        if (prevY <= py && this.fy >= py && this.fx > w.rect.x + 24 * s && this.fx < w.rect.x + w.rect.w - 24 * s) {
          if (!this.topVisible(this.platforms, i, this.fx)) continue;
          if (py < this.monitorAt(this.fx, py).work.y + 40 * s) continue; // maximised windows: too high
          this.fy = py;
          const impact = this.vy;
          this.vx = 0; this.vy = 0;
          this.surface = { kind: "window", id: w.id, title: w.title, x0: w.rect.x, x1: w.rect.x + w.rect.w };
          this.onLand?.(impact / s, this.surface);
          return false;
        }
      }
      const floor = this.floorY();
      if (this.fy >= floor) {
        this.fy = floor;
        const impact = this.vy;
        this.vx = 0; this.vy = 0;
        this.surface = { kind: "floor" };
        this.onLand?.(impact / s, this.surface);
        return false;
      }
    }
    return true;
  }

  /** Keep standing on whatever we're on (window may move/close). Call each frame. */
  async follow(dt: number) {
    if (this.surface.kind === "floor") {
      const fy = this.floorY();
      if (Math.abs(fy - this.fy) > 1) {
        // taskbar slid in/out → hop up / drop down. Busy with something else: carried along by
        // the taskbar, about as fast as it slides (a 60 px snap in one frame looked like a glitch).
        // A big jump (another monitor, a resolution change) still snaps.
        const d = Math.abs(fy - this.fy);
        if (!(d > 12 && this.onFloorShift?.(this.fy, fy))) {
          this.fy = d > 200 * this.scale || d < 1.5 ? fy : this.fy + (fy - this.fy) * Math.min(1, dt * 16);
        }
      }
      return;
    }
    if (this.surface.kind !== "window") return;
    this.windowPoll -= dt;
    if (this.windowPoll > 0) return;
    this.windowPoll = 0.6;
    const sid = this.surface.id;
    let list: WinInfo[] = [];
    try { list = await invoke<WinInfo[]>("get_windows"); } catch { return; }
    if (this.surface.kind !== "window" || this.surface.id !== sid) return;
    const i = list.findIndex((w) => w.id === sid);
    const relX = this.fx - this.surface.x0;
    if (i < 0) return this.drop();
    const r = list[i].rect;
    // ride along with the window
    this.fx = r.x + Math.min(Math.max(relX, 20 * this.scale), r.w - 20 * this.scale);
    this.fy = r.y;
    this.surface.x0 = r.x;
    this.surface.x1 = r.x + r.w;
    if (!this.topVisible(list, i, this.fx) || r.y < this.monitorAt(this.fx, r.y).work.y + 20 * this.scale) this.drop();
  }

  drop() {
    this.launch(0, -100 * this.scale);
    this.onFall?.();
  }

  /** The foreground window's top edge, if it's a good place to sit. */
  async foregroundPerch(): Promise<WinInfo | null> {
    try {
      const w = await invoke<WinInfo | null>("get_foreground");
      if (!w) return null;
      const m = this.monitorAt(w.rect.x + w.rect.w / 2, w.rect.y + 10);
      if (w.rect.y < m.work.y + 120 * this.scale) return null; // maximised or too close to top
      if (w.rect.w < 300 * this.scale) return null;
      const list = await invoke<WinInfo[]>("get_windows");
      const i = list.findIndex((x) => x.id === w.id);
      if (i < 0 || !this.topVisible(list, i, w.rect.x + w.rect.w / 2)) return null;
      return w;
    } catch { return null; }
  }
}
