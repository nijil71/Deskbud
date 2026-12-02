// "Claude is waiting for you" sounds, made live with Web Audio (no files): a soft two-note chime,
// or gentle elevator-style music that loops until you're back. Quiet on purpose; it's a nudge.
// Web Audio makes no Windows media session, so the buddy doesn't dance to it.

export type WaitSound = "off" | "chime" | "music";

const midi = (n: number) => 440 * 2 ** ((n - 69) / 12);

/** A soft electric-piano-ish note: two sines (fundamental + a quiet octave), quick attack, long decay. */
function note(ctx: BaseAudioContext, out: AudioNode, n: number, t: number, len: number, vel: number) {
  const g = ctx.createGain();
  g.gain.setValueAtTime(0, t);
  g.gain.linearRampToValueAtTime(vel, t + 0.015);
  g.gain.exponentialRampToValueAtTime(vel * 0.35, t + 0.25);
  g.gain.exponentialRampToValueAtTime(0.0008, t + len);
  g.connect(out);
  for (const [mul, amp] of [[1, 1], [2, 0.18]] as const) {
    const o = ctx.createOscillator();
    o.type = "sine";
    o.frequency.value = midi(n) * mul;
    const a = ctx.createGain();
    a.gain.value = amp;
    o.connect(a).connect(g);
    o.start(t);
    o.stop(t + len + 0.05);
  }
}

/** Ding-dong. Once. */
export function waitChime() {
  try {
    const ctx = new AudioContext();
    const out = ctx.createGain();
    out.gain.value = 0.22;
    out.connect(ctx.destination);
    const t = ctx.currentTime + 0.05;
    note(ctx, out, 76, t, 1.2, 0.5);        // E5
    note(ctx, out, 72, t + 0.38, 1.6, 0.5); // C5
    setTimeout(() => ctx.close().catch(() => {}), 2600);
  } catch { /* no audio */ }
}

// I – vi – IV – V in C, voiced softly in the middle register; melody from C major pentatonic
const CHORDS = [[48, 60, 64, 67], [45, 57, 60, 64], [41, 57, 60, 65], [43, 55, 59, 62]];
const SCALE = [72, 74, 76, 79, 81, 84];
const BEAT = 60 / 84; // 84 bpm

/** Gentle looping waiting music. start()/stop(); fades in and out; generates as it goes. */
export class WaitMusic {
  private ctx: AudioContext | null = null;
  private out: GainNode | null = null;
  private timer = 0;
  private next = 0;
  private bar = 0;
  private prev = 2;

  get playing() { return !!this.ctx; }

  start() {
    if (this.ctx) return;
    try {
      const ctx = new AudioContext({ latencyHint: "playback" });
      if (ctx.state === "suspended") ctx.resume().catch(() => {});
      const out = ctx.createGain();
      out.gain.setValueAtTime(0, ctx.currentTime);
      out.gain.linearRampToValueAtTime(0.16, ctx.currentTime + 2);
      // a little warmth: roll off the top
      const lp = ctx.createBiquadFilter();
      lp.type = "lowpass"; lp.frequency.value = 2800;
      out.connect(lp).connect(ctx.destination);
      this.ctx = ctx; this.out = out; this.next = ctx.currentTime + 0.1; this.bar = 0;
      const tick = () => { if (this.ctx === ctx) this.schedule(ctx, out); };
      tick();
      this.timer = window.setInterval(tick, 500);
    } catch { this.ctx = null; }
  }

  stop() {
    const ctx = this.ctx, out = this.out;
    this.ctx = null; this.out = null;
    clearInterval(this.timer);
    if (!ctx || !out) return;
    try {
      const t = ctx.currentTime;
      out.gain.cancelScheduledValues(t);
      out.gain.setValueAtTime(out.gain.value, t);
      out.gain.linearRampToValueAtTime(0, t + 1.2);
    } catch { /* closed */ }
    window.setTimeout(() => ctx.close().catch(() => {}), 1500);
  }

  /** Keep ~3 s of music scheduled ahead (a throttled background timer can't make gaps). */
  private schedule(ctx: BaseAudioContext, out: AudioNode) {
    while (this.next < ctx.currentTime + 3) {
      const t = this.next, ch = CHORDS[this.bar % CHORDS.length];
      // chord on beat 1, a soft re-strike on beat 3
      for (const n of ch) { note(ctx, out, n, t, BEAT * 3.6, n < 50 ? 0.32 : 0.16); note(ctx, out, n, t + BEAT * 2, BEAT * 1.8, n < 50 ? 0.12 : 0.07); }
      // melody: a few notes per bar, stepping mostly to neighbours, resting sometimes
      for (let b = 0; b < 4; b++) {
        if (Math.random() < 0.3) continue;
        const step = Math.random() < 0.7 ? (Math.random() < 0.5 ? -1 : 1) : (Math.random() < 0.5 ? -2 : 2);
        this.prev = Math.max(0, Math.min(SCALE.length - 1, this.prev + step));
        note(ctx, out, SCALE[this.prev], t + b * BEAT + (Math.random() < 0.3 ? BEAT / 2 : 0), BEAT * 1.4, 0.2);
      }
      this.next += BEAT * 4;
      this.bar++;
    }
  }
}
