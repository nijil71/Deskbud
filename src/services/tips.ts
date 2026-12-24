// "Did you know": a tip about a feature, at the moment it would help. Rules:
//  • each tip once, ever; at most one tip a day; none on the first day (that's what the welcome and the first steps are for)
//  • spoken through Voice (hourly budget, natural pauses, never in calls or Quiet mode)
//  • waving tips away twice mutes them all (Voice's usual rule, key "tips")
//  • only for things you haven't found yourself (each trigger checks)
import { keysOf } from "../shared/hotkeys.ts";
import { PRIO } from "../ui/prio.ts";
import type { Voice } from "../buddy/voice";
import type { Remember } from "../buddy/memory";
import type { Settings } from "../shared/settings";

export interface TipHooks {
  settings: () => Settings;
  panel: (tab: string) => void;
  /** a calendar is connected and has given meetings */
  hasCalendar: () => boolean;
  /** Claude Code hooks are connected */
  claudeOn: () => Promise<boolean>;
}

export type TipId = "clipboard" | "snip" | "mic" | "calendar" | "claude" | "drop" | "focus" | "launcher";

/** Is a tip allowed now? (pure, for tests) */
export function tipAllowed(id: string, done: Record<string, string>, daysTogether: number, today: string): boolean {
  if (daysTogether < 2) return false;               // the first day belongs to the welcome and the first steps
  if (done[`tip:${id}`]) return false;              // each one once
  if (done["tip-day"] === today) return false;      // one a day
  return true;
}

export class Tips {
  private copies: number[] = [];
  private codeSince = 0;

  private voice: Voice;
  private mem: Remember;
  private hooks: TipHooks;
  constructor(voice: Voice, mem: Remember, hooks: TipHooks) { this.voice = voice; this.mem = mem; this.hooks = hooks; }

  private offer(id: TipId, text: string, button?: { label: string; fn: () => void }) {
    const d = new Date();
    const today = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    if (!tipAllowed(id, this.mem.m.done, this.mem.m.daysTogether, today)) return;
    if (this.voice.mode === "quiet" || this.voice.muted("tips")) return;
    this.voice.auto("tips", `💡 ${text}`, {
      html: true, ms: button ? 0 : 9000, prio: PRIO.low, once: true,
      buttons: button ? [{ label: button.label, primary: true, fn: button.fn }, { label: "Got it", fn: () => {} }] : undefined,
    }, () => { this.mem.once(`tip:${id}`, "ever"); this.mem.once("tip-day"); }); // only once you've really seen it
  }

  /** you copied something */
  onCopy() {
    const now = Date.now();
    this.copies = [...this.copies.filter((t) => now - t < 10 * 60_000), now];
    if (this.copies.length >= 8) {
      const plain = this.hooks.settings().plainPaste;
      this.offer("clipboard", `Copying a lot? I remember your last 30 copies (tray icon → Clipboard history).${plain ? ` <b>${keysOf("paste")}</b> pastes as plain text, without the formatting.` : ""}`,
        { label: "Show me", fn: () => this.hooks.panel("clipboard") });
    }
  }

  /** the foreground window changed */
  onForeground(exe: string, title: string, category: string) {
    const e = exe.toLowerCase();
    if (e === "snippingtool.exe" || e === "screenclippinghost.exe") {
      this.offer("snip", "Snipping? Right-click me → <b>Copy text</b> pulls the text out of a snip, and <b>Pin a snip</b> keeps it floating on top.");
    }
    if ((category === "teams" || category === "mail") && !this.hooks.hasCalendar()) {
      this.offer("calendar", "I can warn you before meetings, with a <b>Join</b> button, if you connect your calendar.", { label: "Connect", fn: () => this.hooks.panel("reminders") });
    }
    if ((category === "terminal" || category === "code") && /claude/i.test(title)) {
      void this.hooks.claudeOn().then((on) => {
        if (!on) this.offer("claude", "Using Claude Code? I can tell you when a long task finishes or needs you, with a button that takes you back to it.", { label: "Set it up", fn: () => this.hooks.panel("settings") });
      });
    }
    // coding for 45 minutes straight without a focus round
    if (category === "code") { if (!this.codeSince) this.codeSince = Date.now(); }
    else this.codeSince = 0;
    if (this.codeSince && Date.now() - this.codeSince > 45 * 60_000) {
      this.offer("focus", "Deep in it? Right-click me → <b>Focus</b> (or a length under it) starts a focus round: I keep quiet and hold reminders until the break.");
    }
  }

  /** a call just ended */
  onCallEnd() {
    if (this.hooks.settings().micHotkey) this.offer("mic", `<b>${keysOf("mic")}</b> mutes your mic in every app at once, and I show a red tag while it's muted.`);
  }

  /** every few minutes, while you're around: general tips for features nobody stumbles on */
  onIdleMoment(days: number) {
    if (days >= 3 && !this.hooks.settings().firstSteps.done.includes("drop")) this.offer("drop", "Drop a file on me: I can convert it, keep it on my shelf until you drag it into another app, or tell you which program is locking it.");
    if (days >= 5 && this.hooks.settings().launcherHotkey) this.offer("launcher", `<b>${keysOf("launcher")}</b> opens my launcher from anywhere: apps, folders, sites and Windows settings.`);
  }
}
