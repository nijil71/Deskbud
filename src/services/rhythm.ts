// The beat of whatever's playing, for the dance (see buddy/dance.ts). The host only listens while
// we ask it to (music playing, dancing on, not in a call); audio never leaves the host process,
// only these numbers come over, about 10 times a second.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { BeatClock, FeelMeter, type Groove } from "../buddy/dance";

export class Rhythm {
  clock = new BeatClock();
  feel = new FeelMeter();
  last: Groove | null = null;
  private activeAt = -1e9;
  private on = false;
  /** beat count when the last drop hit (−∞: none) */
  dropBeat = -Infinity;

  async start() {
    await listen<Groove>("groove", (e) => this.onGroove(e.payload, performance.now()));
  }

  onGroove(g: Groove, now: number) {
    this.last = g;
    if (!g.active) return;
    this.activeAt = now;
    this.clock.update(g, now);
    this.feel.add(g);
    const b = this.clock.beats(now);
    if (g.drop && b - this.dropBeat > 16) this.dropBeat = b;
  }

  /** There's a beat to dance to: seen in the last few seconds (rides over a breakdown or a fill). */
  grooving(now = performance.now()) { return this.clock.locked && this.feel.ready && now - this.activeAt < 6000; }

  /** How hard to dance, 0..1: follows the song getting quieter or louder. */
  get energy() { return this.last && !this.last.silent ? Math.min(1, Math.max(0.25, this.last.loud)) : 0.6; }

  /** Ask the host to start / stop listening (cheap to call often: only changes are sent). */
  listen(on: boolean) {
    if (on === this.on) return;
    this.on = on;
    invoke("beat_listen", { on }).catch(() => {});
    if (!on) this.forget();
  }

  /** A different song: its own feel, and a fresh lock on its beat. */
  forget() { this.clock.reset(); this.feel.reset(); this.activeAt = -1e9; this.dropBeat = -Infinity; }
}

export const rhythm = new Rhythm();
