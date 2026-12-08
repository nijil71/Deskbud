// The first-run tour: a few short bubbles, each with him acting it out. Offered on the first day
// (and from Help / the tray any time). Clicking the bubble away, or anything important popping up
// (a meeting, Claude), ends it quietly.
import { PRIO } from "./prio.ts";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "./overlay";

interface Step { act?: () => void; text: string; extra?: { label: string; fn: () => void } }
export interface TourHooks {
  /** open a panel tab (Help, Reminders…) */
  panel: (tab: string) => void;
  /** is a calendar already connected? (then that step is skipped) */
  hasCalendar: () => boolean;
}

let running = false;
export const tourRunning = () => running;

/** Show one bubble and wait for a button. Resolves "next", "stop", or "gone" (it was replaced or clicked away). */
function step(ui: Overlay, text: string, buttons: { label: string; primary?: boolean; v: string; fn?: () => void }[]): Promise<string> {
  return new Promise((done) => {
    let settled = false;
    const finish = (v: string) => { if (!settled) { settled = true; clearInterval(watch); done(v); } };
    ui.say(text, { html: true, ms: 0, key: "!tour", once: true, buttons: buttons.map((b) => ({ label: b.label, primary: b.primary, fn: () => { b.fn?.(); finish(b.v); } })) });
    const shown = ui.sayCount;
    // replaced by something else, or clicked away: the tour ends
    const watch = window.setInterval(() => {
      if (!ui.bubbleVisible || ui.sayCount !== shown) finish("gone");
    }, 400);
  });
}

export async function runTour(b: Buddy, ui: Overlay, hooks: TourHooks, opts: { intro: boolean }) {
  if (running) return;
  running = true;
  try {
    if (opts.intro) {
      void b.play("wave", undefined, { force: true });
      await new Promise((r) => setTimeout(r, 600));
      const v = await step(ui, "Hi! I'm your desk buddy 👋<br><small>Want a quick tour? Six short bubbles.</small>", [
        { label: "Show me", primary: true, v: "next" },
        { label: "Maybe later", v: "stop", fn: () => setTimeout(() => ui.say("Okay! Right-click me → Help any time 👋", { ms: 4000 }), 400) },
      ]);
      if (v !== "next") return;
    }
    const steps: Step[] = [
      { act: () => void b.play("holdSign", { text: "Right-click!", dur: 5 }, { force: true }),
        text: "<b>Right-click me</b> for almost everything: the focus timer, notes, snips, your next meeting and settings." },
      { act: () => void b.play("catchPaper", { text: "" }, { force: true }),
        text: "<b>Drop files on me.</b> I convert them, hold them on my shelf until you drag them into another app, copy the text out of pictures, or tell you which program is locking a file." },
      { act: () => void b.play("holdSign", { text: "⌨️", dur: 5 }, { force: true }),
        text: "<b>Shortcuts that work anywhere</b><br><small><b>Ctrl+Alt+Space</b> launcher · <b>Ctrl+Alt+V</b> paste as plain text<br><b>Ctrl+Alt+M</b> mute your mic · <b>Ctrl+Alt+T</b> keep a window on top</small>" },
      { act: () => void b.play("holdSign", { text: "💧", dur: 5 }, { force: true }),
        text: "<b>While you work</b>, I keep Teams green when you step away, pause your music when a call starts, and remind you to drink water and rest your eyes, at a natural pause." },
      ...(hooks.hasCalendar() ? [] : [{
        act: () => void b.play("holdSign", { text: "📅", dur: 5 }, { force: true }),
        text: "<b>Meetings:</b> connect your calendar (classic Outlook just works) and I'll warn you 5 minutes before, with a <b>Join</b> button.",
        extra: { label: "Connect", fn: () => hooks.panel("reminders") },
      }]),
      { act: () => void b.play("celebrate", undefined, { force: true }),
        text: "That's it! Drag me, throw me, pet my head.<br><small>Everything I can do is under <b>right-click → Help</b>.</small>" },
    ];
    for (let i = 0; i < steps.length; i++) {
      const s = steps[i], last = i === steps.length - 1;
      s.act?.();
      await new Promise((r) => setTimeout(r, 350)); // let the pose start before the bubble
      const buttons = last
        ? [{ label: "Done", primary: true, v: "next" }, { label: "Open Help", v: "next", fn: () => hooks.panel("help") }]
        : [{ label: `Next (${i + 1}/${steps.length})`, primary: true, v: "next" },
           ...(s.extra ? [{ label: s.extra.label, v: "next", fn: s.extra.fn }] : []),
           { label: "Skip", v: "stop" }];
      const v = await step(ui, s.text, buttons);
      if (v !== "next") return;
    }
  } finally { running = false; }
}
