// Background noise for focus: brown, pink, rain and waves, all made live with Web Audio.
// No audio files (the download stays small) and no loop seams: two white-noise buffers of different
// lengths (13 s and 17 s) play together, so the pattern only repeats every ~3.7 minutes, and
// colouring happens in live filters after them, so there's never a click where a buffer wraps.
// Starts and stops with a gentle fade, never fades out on its own while playing.
//
// Web Audio creates no Windows media session, so the buddy doesn't mistake this for music and dance.

export type NoiseKind = "brown" | "pink" | "rain" | "waves";

export const NOISE_KINDS: { id: NoiseKind; label: string }[] = [
  { id: "brown", label: "Brown noise" },
  { id: "pink", label: "Pink noise" },
  { id: "rain", label: "Rain" },
  { id: "waves", label: "Waves" },
];

const FADE = 1.5; // seconds

export class Noise {
  private ctx: AudioContext | null = null;
  private master: GainNode | null = null;
  private kind: NoiseKind | null = null;
  private drops = 0;
  private vol = 0.35;

  get playing(): NoiseKind | null { return this.kind; }

  /** Start (or switch to) `kind` at `volume` 0..1. Switching dips briefly to silence, then fades in. */
  play(kind: NoiseKind, volume: number) {
    this.vol = Math.max(0, Math.min(1, volume));
    if (this.kind === kind && this.ctx) { this.setVolume(this.vol); return; }
    this.stop(true);
    try {
      const ctx = new AudioContext({ latencyHint: "playback" });
      const master = ctx.createGain();
      master.gain.setValueAtTime(0, ctx.currentTime);
      master.gain.linearRampToValueAtTime(this.level(), ctx.currentTime + FADE);
      master.connect(ctx.destination);
      if (ctx.state === "suspended") ctx.resume().catch(() => {});
      this.ctx = ctx; this.master = master; this.kind = kind;
      build(ctx, kind, master);
      if (kind === "rain") this.startDrops();
    } catch { this.ctx = null; this.master = null; this.kind = null; }
  }

  setVolume(volume: number) {
    this.vol = Math.max(0, Math.min(1, volume));
    if (!this.ctx || !this.master) return;
    const t = this.ctx.currentTime;
    this.master.gain.cancelScheduledValues(t);
    this.master.gain.setValueAtTime(this.master.gain.value, t);
    this.master.gain.linearRampToValueAtTime(this.level(), t + 0.3);
  }

  /** Fade out and release the audio device (`now`: no fade, for switching sounds). */
  stop(now = false) {
    const ctx = this.ctx, master = this.master;
    this.ctx = null; this.master = null; this.kind = null;
    clearInterval(this.drops); this.drops = 0;
    if (!ctx || !master) return;
    const fade = now ? 0.05 : FADE;
    try {
      const t = ctx.currentTime;
      master.gain.cancelScheduledValues(t);
      master.gain.setValueAtTime(master.gain.value, t);
      master.gain.linearRampToValueAtTime(0, t + fade);
    } catch { /* closed already */ }
    // each context closes on its own timer (switching twice quickly must not leave one open)
    window.setTimeout(() => { ctx.close().catch(() => {}); }, fade * 1000 + 100);
  }

  /** Perceived loudness: the slider is roughly linear to the ear, and full scale stays polite. */
  private level() { return 0.6 * this.vol * this.vol; }

  /** Raindrops: short bright ticks at random times, scheduled a little ahead on the audio clock
   *  (so a throttled timer in a background window can't make gaps). */
  private startDrops() {
    const ctx = this.ctx!, out = this.master!;
    const tick = ctx.createBuffer(1, Math.round(ctx.sampleRate * 0.03), ctx.sampleRate);
    const d = tick.getChannelData(0);
    for (let i = 0; i < d.length; i++) d[i] = (Math.random() * 2 - 1) * Math.exp(-i / (ctx.sampleRate * 0.004));
    let ahead = ctx.currentTime + 0.2;
    const schedule = () => {
      if (this.ctx !== ctx) return;
      while (ahead < ctx.currentTime + 2.5) {
        ahead += 0.02 + Math.random() * 0.12;
        const src = ctx.createBufferSource();
        src.buffer = tick;
        const bp = ctx.createBiquadFilter();
        bp.type = "bandpass"; bp.frequency.value = 2500 + Math.random() * 4500; bp.Q.value = 1.5;
        const g = ctx.createGain();
        g.gain.value = 0.04 + Math.random() * Math.random() * 0.25;
        src.connect(bp).connect(g).connect(out);
        src.start(ahead);
      }
    };
    schedule();
    this.drops = window.setInterval(schedule, 1000);
  }
}

// ---------------------------------------------------------------- the sounds

function white(ctx: BaseAudioContext, secs: number): AudioBufferSourceNode {
  const buf = ctx.createBuffer(1, Math.round(ctx.sampleRate * secs), ctx.sampleRate);
  const d = buf.getChannelData(0);
  for (let i = 0; i < d.length; i++) d[i] = Math.random() * 2 - 1;
  const src = ctx.createBufferSource();
  src.buffer = buf;
  src.loop = true;
  return src;
}

/** Two looping white buffers of coprime-ish lengths, mixed: a long, seamless white source. */
function source(ctx: BaseAudioContext): AudioNode {
  const mix = ctx.createGain();
  mix.gain.value = Math.SQRT1_2;
  for (const secs of [13, 17]) { const s = white(ctx, secs); s.connect(mix); s.start(); }
  return mix;
}

/** One-pole low-pass y = g·x + p·y[-1], as a live IIR filter. */
function onePole(ctx: BaseAudioContext, g: number, p: number) {
  return ctx.createIIRFilter([g], [1, -p]);
}

/** Brown (red) noise: a leaky integrator of white, plus a gentle high-pass to keep the speaker
 *  cone from drifting. Deep and soft, the one people pick for focus. */
function brown(ctx: BaseAudioContext, input: AudioNode): AudioNode {
  const lp = onePole(ctx, 0.02, 0.98);
  const hp = ctx.createBiquadFilter();
  hp.type = "highpass"; hp.frequency.value = 25;
  const g = ctx.createGain();
  g.gain.value = 3.2;
  input.connect(lp).connect(hp).connect(g);
  return g;
}

/** Pink noise: Paul Kellet's three-pole approximation, as parallel live filters. */
function pink(ctx: BaseAudioContext, input: AudioNode): AudioNode {
  const sum = ctx.createGain();
  sum.gain.value = 0.12;
  for (const [g, p] of [[0.0990460, 0.99765], [0.2965164, 0.963], [1.0526913, 0.57]]) input.connect(onePole(ctx, g, p)).connect(sum);
  const direct = ctx.createGain();
  direct.gain.value = 0.1848;
  input.connect(direct).connect(sum);
  return sum;
}

/** The steady sound for `kind`, into `out` (exported so a check can render it offline). */
export function build(ctx: BaseAudioContext, kind: NoiseKind, out: AudioNode) {
  const src = source(ctx);
  if (kind === "brown") { brown(ctx, src).connect(out); return; }
  if (kind === "pink") { pink(ctx, src).connect(out); return; }
  if (kind === "rain") {
    // steady hiss of rain on a roof: pink noise, low end and harsh top taken off; drops added on top
    const hp = ctx.createBiquadFilter(); hp.type = "highpass"; hp.frequency.value = 350;
    const lp = ctx.createBiquadFilter(); lp.type = "lowpass"; lp.frequency.value = 7000;
    const g = ctx.createGain(); g.gain.value = 0.9;
    // a slow, small swell so it doesn't sound like a fan
    swell(ctx, g.gain, 0.9, 0.12, [0.05, 0.083]);
    pink(ctx, src).connect(hp).connect(lp).connect(g).connect(out);
    return;
  }
  // waves: brown noise breathing in and out, brighter as each wave breaks
  const b = brown(ctx, src);
  const lp = ctx.createBiquadFilter(); lp.type = "lowpass"; lp.frequency.value = 900; lp.Q.value = 0.3;
  const g = ctx.createGain(); g.gain.value = 0.55;
  swell(ctx, g.gain, 0.55, 0.42, [0.071, 0.113]);
  swell(ctx, lp.frequency, 900, 500, [0.071, 0.113]);
  b.connect(lp).connect(g).connect(out);
}

/** Modulate `param` around `base` by up to ±`depth` with two slow sine LFOs at unrelated rates,
 *  so the rhythm never quite repeats. */
function swell(ctx: BaseAudioContext, param: AudioParam, base: number, depth: number, hz: number[]) {
  param.value = base;
  for (const f of hz) {
    const o = ctx.createOscillator();
    o.frequency.value = f;
    const amt = ctx.createGain();
    amt.gain.value = depth / hz.length;
    o.connect(amt).connect(param);
    o.start(ctx.currentTime + Math.random() * 5);
  }
}
