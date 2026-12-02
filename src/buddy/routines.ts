// Plays out what life.ts decides: each activity is a little scene with a place and several steps
// (walk to the clock corner → sip a coffee → sit with it → another sip), like the scenario points
// GTA's pedestrians use. Commitment comes free: once he starts, he finishes, unless something
// more important comes along (a reminder, you picking him up). He waits that out and carries on
// where he was; if he's been knocked somewhere else, or it's time to focus / sleep / type along,
// he drops it.
import type { Buddy } from "./buddy";
import { Needs, NEEDS, scoreAll, choose, fxOf, type ActivityId, type LifeCtx, type NeedLevels, type Scored } from "./life";
import { pick, rand } from "./pose";
import { fondness } from "./diary";

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** What the brain lends the routines: its view of you and the world, and a few moves it owns. */
export interface LifeHost {
  /** something more important owns him now: away, focus, a call, quiet mode, dancing, typing along */
  preempted(): boolean;
  ctx(): Omit<LifeCtx, "needs" | "since" | "stillFor">;  // (urges included)
  /** the middle of your foreground window, screen px (null when unknown) */
  youX(): number | null;
  /** look at your foreground window for a while */
  watchYou(ms: number): void;
  climb(): Promise<void>;
  hopDown(): Promise<void>;
  canVisitScreen(): boolean;
  visitScreen(): Promise<boolean>;
  /** maybe say something that fits this moment (lines.ts); true if a bubble went up */
  speak(concept: string): boolean;
}

/** Kept in deskbud.json (Memory.life) so he wakes up tomorrow feeling the same. */
export interface LifeSave {
  needs: Partial<NeedLevels>;
  /** his favourite spot: a fraction across his screen's floor. Drifts to where you pet him. */
  homeFrac: number;
  /** activity → epoch ms it last ran */
  last: Record<string, number>;
  /** how many of each today ("third coffee") */
  today?: { day: string; n: Record<string, number> };
  /** activity → times you petted him during it: those become his favourites (diary.fondness) */
  likes?: Record<string, number>;
}

const dayKey = () => new Date().toDateString();

export class Routines {
  needs: Needs;
  homeFrac: number;
  private last: Record<string, number>;
  private movedAt = Date.now();
  /** the activity under way ("" between them), and the scores it won with (for debugging) */
  current: ActivityId | "" = "";
  lastScores: Scored[] = [];
  private surface0 = "";

  constructor(private b: Buddy, private host: LifeHost, saved: LifeSave | null | undefined, private onSave: () => void) {
    this.needs = new Needs(saved?.needs);
    this.homeFrac = typeof saved?.homeFrac === "number" ? Math.min(0.95, Math.max(0.05, saved.homeFrac)) : 0.78;
    this.last = { ...(saved?.last ?? {}) };
    if (saved?.today?.day === dayKey()) { this.day = saved.today.day; this.today = { ...saved.today.n }; }
    this.likes = { ...(saved?.likes ?? {}) };
  }

  save(): LifeSave {
    return { needs: { ...this.needs.v }, homeFrac: this.homeFrac, last: { ...this.last }, today: { day: this.day, n: { ...this.today } }, likes: { ...this.likes } };
  }
  likes: Record<string, number> = {};

  private day = "";
  private today: Record<string, number> = {};
  /** How many of each activity he's done today. */
  todayCounts(): Record<string, number> { return this.day === dayKey() ? this.today : {}; }
  private countToday(id: string) {
    if (this.day !== dayKey()) { this.day = dayKey(); this.today = {}; }
    this.today[id] = (this.today[id] ?? 0) + 1;
  }

  /** Seconds since each activity last ran. */
  private since(now = Date.now()) {
    const out: Record<string, number> = {};
    for (const [k, t] of Object.entries(this.last)) out[k] = Math.max(0, (now - t) / 1000);
    return out;
  }

  ctx(now = Date.now()): LifeCtx {
    const h = this.host.ctx();
    // what he's noticed lately × what he's learned you like
    const urges: Partial<Record<ActivityId, number>> = { ...(h.urges ?? {}) };
    for (const [id, k] of Object.entries(fondness(this.likes))) urges[id as ActivityId] = (urges[id as ActivityId] ?? 1) * k;
    return { ...h, urges, needs: { ...this.needs.v }, since: this.since(now), stillFor: (now - this.movedAt) / 1000 };
  }

  // ------------------------------------------------------------------ you, interacting

  /** Petting is what he's social for; and the spot he gets petted in becomes his favourite. */
  petted() {
    this.needs.add({ social: 0.25, fun: 0.05 });
    // petted while juggling / reading / napping…: that's something you like seeing him do
    if (this.current && this.current !== "potter") this.likes[this.current] = (this.likes[this.current] ?? 0) + 1;
    const w = this.b.world, [lo, hi] = this.floorRange();
    if (w.surface.kind === "floor" && hi > lo) this.homeFrac += ((w.fx - lo) / (hi - lo) - this.homeFrac) * 0.2;
    this.onSave();
  }
  poked(by: number) { this.needs.add({ social: 0.06, fun: by > 0 ? 0.06 : 0 }); }
  waved() { this.needs.add({ social: 0.15 }); }

  // ------------------------------------------------------------------ choosing and playing

  /** Pick the activity his needs call for and play it to the end. */
  async runOne() {
    const b = this.b, now = Date.now();
    this.needs.update(now);
    if (this.host.preempted()) { await sleep(300); return; }
    const c = this.ctx(now);
    this.lastScores = scoreAll(c);
    const id = choose(this.lastScores);
    this.current = id;
    this.countToday(id);
    this.surface0 = b.world.surface.kind;
    let done = false;
    try {
      done = await this.play(id, c);
    } finally {
      b.lookAt = null;
      this.current = "";
      this.last[id] = Date.now();
      this.needs.update();
      this.needs.add(fxOf(id), done ? 1 : 0.5);
      // needs met → a touch brighter; all empty → a touch flatter (Mood drifts back on its own)
      b.mood.nudge((0.45 - this.needs.lack) * 0.03);
      this.onSave();
    }
  }

  private async play(id: ActivityId, c: LifeCtx): Promise<boolean> {
    const b = this.b, w = b.world, s = w.scale;
    const floorThing = id === "coffee" || id === "visit" || id === "workAlong" || id === "explore";
    // in work mode he lives on the taskbar; anywhere, going somewhere means getting down first
    if (c.onWindow && (floorThing || c.mode === "work")) {
      if (!c.roam) { if (floorThing) return this.lounge(); }
      else { await this.host.hopDown(); this.surface0 = w.surface.kind; if (id === "explore") return true; }
    }
    switch (id) {
      case "lounge": return this.lounge();
      case "coffee": {
        await this.walkTo(this.cornerX());
        this.lookAtCorner();
        await this.act("idle", { dur: rand(1.2, 2) }); // checks the time
        b.lookAt = null;
        this.host.speak("coffee");
        if (!(await this.act("coffee"))) return false;
        if (!(await this.act("sit", { dur: rand(6, 11) }))) return false;
        const ok = await this.act("coffee");
        if (ok) b.mood.nudge(0.02, 0.06);
        return ok;
      }
      case "read": {
        if (c.mode === "chill" && c.roam && !c.onWindow && Math.random() < 0.35) {
          await this.host.climb();
          this.surface0 = w.surface.kind;
        } else await this.goHome(0.7);
        if (!(await this.act("read"))) return false;
        if (c.energy < 0.4 && Math.random() < 0.5) { // dozes off over the book
          if (!(await this.act("sleep", { sitting: true, dur: rand(6, 12) }))) return false;
          if (!(await this.act("wakeUp"))) return false;
          this.host.speak("read.doze");
          return true;
        }
        return Math.random() < 0.5 ? this.act("read") : this.act("stretch");
      }
      case "play": {
        const toys = ["juggle", "yoyo", "doodle", "juggle", "yoyo", "doodle", "magic"].filter((t) => b.has(t));
        const first = pick(toys);
        if (!(await this.act(first))) return false;
        if (Math.random() < 0.5 * c.energy + 0.2) {
          if (!(await this.act("idle", { dur: rand(1.5, 3.5) }))) return false;
          if (!(await this.act(pick(toys.filter((t) => t !== first))))) return false;
        }
        this.host.speak("play.done");
        if (this.needs.v.rest < 0.35) return this.act("pant");
        return true;
      }
      case "explore": {
        if (c.multiScreen && this.host.canVisitScreen() && Math.random() < 0.35) {
          await this.act("lookAround");
          const went = await this.host.visitScreen();
          this.moved();
          return went;
        }
        const [lo, hi] = w.range(), mid = (lo + hi) / 2;
        const x = w.fx > mid ? rand(lo, lo + (hi - lo) * 0.35) : rand(hi - (hi - lo) * 0.35, hi);
        await this.walkTo(x);
        this.host.speak("explore.arrive");
        if (!(await this.act("lookAround"))) return false;
        const r = Math.random();
        if (c.mode === "chill" && r < 0.3) return this.act("peek");
        if (c.mode === "chill" && r < 0.55) { await this.host.climb(); this.surface0 = w.surface.kind; return true; }
        if (!(await this.act("turn"))) return false;
        return this.act("lookAround");
      }
      case "visit": {
        const you = this.host.youX();
        if (you != null) {
          const [lo, hi] = w.range();
          await this.walkTo(Math.min(hi, Math.max(lo, you + rand(-120, 120) * s)));
          b.facing = Math.sign(you - w.fx) || b.facing;
        }
        const stay = rand(14, 24);
        this.host.watchYou(stay * 1000);
        if (!(await this.act("idle", { dur: rand(1.5, 2.5) }))) return false;
        this.host.speak("visit");
        if (Math.random() < 0.5 && !(await this.act("wave"))) return false; // a little "hi", no bubble
        return this.act("sit", { dur: stay });
      }
      case "workAlong": {
        const you = this.host.youX();
        if (you != null) {
          const [lo, hi] = w.range();
          await this.walkTo(Math.min(hi, Math.max(lo, you + pick([-1, 1]) * rand(160, 320) * s)));
        }
        this.host.speak("workAlong");
        if (!(await this.act("focus", { dur: rand(20, 35) }))) return false;
        return this.act("stretch");
      }
      case "music": {
        if (!(await this.act("music"))) return false;
        if (!b.musicOn) return true;
        if (!(await this.act("idle", { dur: rand(5, 9) }))) return false; // bobs along standing
        return b.musicOn ? this.act("music") : true;
      }
      case "nap": {
        await this.goHome(0.8);
        if (!(await this.act("sit", { dur: rand(2, 4) }))) return false;
        const late = c.phase === "over" || c.phase === "night";
        if (!(await this.act("sleep", { sitting: true, cap: late, dur: rand(25, 60) }))) return false;
        if (!(await this.act("wakeUp"))) return false;
        this.host.speak("nap.wake");
        return Math.random() < 0.6 ? this.act("stretch") : true;
      }
      case "stretchLegs": {
        if (!(await this.act("stretch"))) return false;
        if (c.roam) {
          const [lo, hi] = w.range();
          await this.walkTo(Math.min(hi, Math.max(lo, w.fx + pick([-1, 1]) * rand(90, 260) * s)));
        }
        return this.act("lookAround");
      }
      case "potter": {
        const r = Math.random();
        if (c.energy < 0.5 && r < 0.25) return this.act("yawn");
        if (r < 0.35) return this.act("lookAround");
        if (r < 0.45) { await this.act("turn"); return this.act("idle", { dur: rand(2, 4) }); }
        if (r < 0.55) return this.host.speak("muse") ? this.act("think", { text: "" }) : this.act("lookAround");
        return this.act(c.onWindow ? "sit" : "idle", { dur: rand(4, 9) });
      }
    }
  }

  private async lounge() {
    await this.goHome(0.55);
    const sitDur = () => rand(8, 15);
    if (!(await this.act("sit", { dur: sitDur() }))) return false;
    if (Math.random() < 0.6 && !(await this.act("lookAround"))) return false;
    return this.act("sit", { dur: sitDur() });
  }

  // ------------------------------------------------------------------ places

  /** The floor of the screen he's on: his walking range, ignoring the window he may be standing on. */
  private floorRange(): [number, number] {
    const w = this.b.world, m = w.monitorAt(w.fx).work, pad = 70 * w.scale;
    return [m.x + pad, m.x + m.w - pad];
  }
  homeX() { const [lo, hi] = this.floorRange(); return lo + (hi - lo) * this.homeFrac; }
  /** the clock corner of the taskbar */
  cornerX() { const [lo, hi] = this.floorRange(); return hi - 40 * this.b.world.scale; }

  private lookAtCorner() {
    const w = this.b.world, m = w.monitorAt(w.fx).work, o = w.windowOrigin(), s = w.scale;
    this.b.lookAt = { x: (m.x + m.w - 50 * s - o.x) / s, y: (m.y + m.h + 20 * s - o.y) / s };
  }

  /** Head home first, sometimes: only from the floor, when it's a fair way off. */
  private async goHome(p: number) {
    const w = this.b.world;
    if (!this.host.ctx().roam || w.surface.kind !== "floor" || Math.random() > p) return;
    if (Math.abs(this.homeX() - w.fx) > 160 * w.scale) await this.walkTo(this.homeX() + rand(-40, 40) * w.scale);
  }

  private async walkTo(x: number) {
    const w = this.b.world;
    if (!this.host.ctx().roam) return true;
    const [lo, hi] = w.range();
    const tx = Math.min(hi, Math.max(lo, x));
    const dist = Math.abs(tx - w.fx) / w.scale;
    if (dist < 12) return true;
    const ok = await this.act("walk", { x: tx, maxT: Math.min(30, dist / 55 + 2) });
    this.moved();
    return ok;
  }

  private moved() { this.movedAt = Date.now(); }

  // ------------------------------------------------------------------ steps

  /** Stop the activity: something more important owns him, or he's not where he started. */
  private stopNow() {
    return this.host.preempted() || this.b.world.surface.kind !== this.surface0;
  }

  /** Play one step. If something cuts in (a reaction, a reminder, a drag), wait for it to finish
   *  and carry on with the next step, the way a ped picks its scenario back up. */
  private async act(name: string, args?: any): Promise<boolean> {
    for (let attempt = 0; attempt < 2; attempt++) {
      if (this.stopNow()) return false;
      const t0 = Date.now();
      if (await this.b.play(name, args)) return true;
      if (!(await this.waitFree())) return false;
      if (Date.now() - t0 > 400) return true; // it had got going: count it and move on
    }
    return false;
  }

  private async waitFree() {
    const b = this.b, t0 = Date.now();
    while (b.actionName && b.priority >= 1) {
      if (Date.now() - t0 > 60_000) return false;
      await b.whenDone();
      await sleep(60);
    }
    return !this.stopNow();
  }

  /** One line for logs / the dev console: needs and what won. */
  describe() {
    const n = NEEDS.map((k) => `${k} ${this.needs.v[k].toFixed(2)}`).join(" · ");
    const top = this.lastScores.slice(0, 4).map((x) => `${x.id} ${x.score.toFixed(2)}`).join(", ");
    return `${this.current || "between"} | ${n} | ${top}`;
  }
}
