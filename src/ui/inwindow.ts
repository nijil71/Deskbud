// While you use his window he's in it (panel/him.ts), not on the taskbar: there's only one of him. He fades
// out here, with everything beside him, and he's back the moment anything needs him here: a bubble, his
// menu, "Hey buddy", an animation you asked for, or you going back to another window.
import { emit, listen } from "@tauri-apps/api/event";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "./overlay";

/** his window says it's still there every 2 s; without a word for this long, it's gone */
const GONE_MS = 5000;
/** once something brought him back, this long with nothing going on before he leaves again */
const SETTLE_MS = 1500;
/** what he does out on the screen, for you to see. A drink or a stretch of his own doesn't count. */
const SEEN_HERE = new Set(["point", "voice", "rocket", "dvd", "yeet", "zoomies", "ninja", "fireworks", "headspin", "camera", "holdSign", "celebrate"]);

export class InWindow {
  private here = 0;       // when his window last said he's in it (0: he isn't)
  private busyUntil = 0;
  private timer = 0;
  private told: boolean | null = null;

  constructor(private b: Buddy, private ui: Overlay, private locked: () => boolean) {}

  async start() {
    await listen<boolean>("him-here", (e) => {
      const was = this.here;
      this.here = e.payload ? performance.now() : 0;
      if (!was && e.payload) this.told = null; // (a new visit: he's told whether he may, whatever it was before)
      this.check();
    });
  }

  /** Something to watch on the taskbar: he stays here for it. */
  stay(ms: number) { this.busyUntil = Math.max(this.busyUntil, performance.now() + ms); this.check(); }

  /** something is going on here that he's part of */
  private needed() {
    const b = this.b;
    return this.ui.bubbleVisible || this.ui.menuOpen || b.dragging || !!b.glow || b.hidden || this.locked()
      || SEEN_HERE.has(b.actionName) || b.world.surface.kind === "air";
  }

  private check = () => {
    const now = performance.now();
    if (this.here && now - this.here > GONE_MS) this.here = 0;
    if (this.here && this.needed()) this.busyUntil = Math.max(this.busyUntil, now + SETTLE_MS);
    const away = !!this.here && now >= this.busyUntil;
    if (away !== this.b.inWindow) {
      this.b.inWindow = away;
      this.b.stayPut(away, "window");
      document.body.classList.toggle("in-window", away);
      this.b.syncHitbox(away ? [] : this.ui.interactiveRects());
      this.b.wake();
    }
    // his window: he may be drawn there, or he's needed here
    if (this.here && away !== this.told) { this.told = away; void emit("him-may", away).catch(() => {}); }
    clearTimeout(this.timer);
    if (this.here) this.timer = window.setTimeout(this.check, 120);
  };
}
