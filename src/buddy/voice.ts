// Decides whether the buddy may speak up on its own. Rules (from what made Clippy hated
// and what Desktop Goose users asked for):
//  • a budget of unprompted bubbles per hour, set by the mode (quiet 0 · work 2 · chill 5). It covers
//    everything he starts himself: chatter, and offers about what you just did (a copy, a download…).
//    Chatter always leaves one for an offer, and an offer you take up isn't counted
//  • only at natural breakpoints: never while you're typing or in a call
//  • closing a bubble only closes it. "Don't show these" (behind its ···) is what stops a kind
//  • "Quiet for 1 hour" is Quiet mode for a while: only meetings and things waiting for your answer
// Anything you trigger yourself (clicking, the menu) bypasses all of this.
import type { Overlay } from "../ui/overlay";
import type { SayOpts } from "./buddy";
import type { Memory, Settings } from "../shared/settings";
import { roomFor } from "./budget";


interface Pending { key: string; text: string; opts: SayOpts; at: number; onSaid?: () => void; }

export class Voice {
  private sent: { at: number; key: string; chat: boolean }[] = [];
  /** kinds the code checks before speaking: the ones "Don't show these" can stop */
  private kinds = new Set<string>();
  private pending: Pending[] = [];
  inCall = false;
  idleMs = 0;

  constructor(private ui: Overlay, public s: Settings, public mem: Memory, private save: () => void) {}

  get mode(): Settings["mode"] {
    if (Date.now() < this.s.shhUntil) return "quiet";
    return this.s.mode;
  }
  /** he's in his own window with you: small talk doesn't fetch him out of it (main.ts sets this) */
  inWindow = () => false;
  get shushed() { return Date.now() < this.s.shhUntil; }

  muted(key: string) { this.kinds.add(key); return !!this.mem.muted[key]; }

  /** Spend one unit of the hourly budget on small talk, if the rules allow speaking now. */
  allow(key: string): boolean { return this.spend(key, true); }

  /** The same for something you could use: an offer about what you just did, your notes, the brief.
   *  `matters`: it can't be found out later (a bill's due date, a full disk): it's counted, but a full hour
   *  doesn't stop it. Quiet mode and calls do. */
  offer(key: string, matters = false): boolean { return this.spend(key, false, matters); }

  private spend(key: string, chat: boolean, matters = false): boolean {
    if (this.muted(key) || this.inCall || this.mode === "quiet" || (chat && this.inWindow() && !key.startsWith("!"))) return false;
    const now = Date.now();
    this.sent = this.sent.filter((s) => now - s.at < 3_600_000);
    if (!matters && !roomFor(this.sent, this.mode, chat)) return false;
    this.sent.push({ at: now, key, chat });
    return true;
  }

  /** Is a non-verbal reaction OK (animation only)? Looser than allow(): no budget. */
  mayReact(key: string) {
    return this.mode !== "quiet" && !this.inCall && !this.muted(key) && (!this.inWindow() || key.startsWith("!"));
  }

  /** Queue an unprompted line; it's spoken at the next natural pause (if still allowed). */
  auto(key: string, text: string, opts: SayOpts = {}, onSaid?: () => void): boolean {
    if (this.mode === "quiet" || this.muted(key)) return false;
    if (this.pending.some((p) => p.key === key)) return false;
    this.pending.push({ key, text, opts, at: Date.now(), onSaid });
    if (this.pending.length > 3) this.pending.shift();
    this.flush();
    return true;
  }

  /** Called on every presence update (≈5s) and app switch: speak if it's a good moment. */
  flush() {
    const now = Date.now();
    this.pending = this.pending.filter((p) => now - p.at < 10 * 60_000); // stale chatter is dropped
    if (!this.pending.length || this.ui.bubbleVisible || this.inCall || this.inWindow()) return;
    // natural breakpoint: you've paused for a moment (not mid-typing) but are still around
    if (this.idleMs < 2500 || this.idleMs > 10 * 60_000) return;
    const p = this.pending[0];
    if (!this.allow(p.key)) {
      if (this.muted(p.key) || this.mode === "quiet") this.pending.shift();
      return;
    }
    this.pending.shift();
    this.say(p.key, p.text, p.opts);
    p.onSaid?.(); // only now does it count as said (lines.ts won't repeat it for a while)
  }

  /** Speak now (budget already handled by the caller), remembering which key is showing. */
  say(key: string, text: string, opts: SayOpts = {}) {
    this.ui.say(text, { ...opts, key });
  }

  /** Can this kind be switched off from its own bubble? Not what someone is waiting for (keys with "!"). */
  canMute(key: string) { return !!key && !key.startsWith("!") && this.kinds.has(key); }

  /** "Don't show these": the only way a kind stops. Settings brings them back (unmuteAll). */
  mute(key: string) {
    this.mem.muted[key] = true;
    this.pending = this.pending.filter((p) => p.key !== key);
    this.save();
  }

  /** You used it (pressed its button): it was worth it, so it doesn't count against the hour. */
  engaged(key: string) {
    const i = this.sent.findIndex((s) => s.key === key);
    if (i >= 0) this.sent.splice(i, 1);
  }

  unmuteAll() { this.mem.muted = {}; this.mem.dismissed = {}; this.save(); }
}
