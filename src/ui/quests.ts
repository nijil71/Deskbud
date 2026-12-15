// First steps: after the welcome window, three things to try with him on the real desktop (right-click
// him, drop a file on him, rub his head). Learning by doing, not reading: each one is ticked off the
// moment you do it, wherever you found it.
//   • a small sparkle button beside his head, its ring filling as you go; click it for the list,
//     right-click it to hide them for good
//   • his "well done" waits until no bubble or menu is up, so it never covers what you just did
//     (the convert offer after a drop, the menu itself)
//   • gone once all three are done, hidden, or after a week (shared/onboard.ts stepsActive)
import { PRIO } from "./prio.ts";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "./overlay";
import { icon } from "../shared/icons";
import { patchSettings, type Settings } from "../shared/settings";
import { FIRST_STEPS, markStep, stepsActive, type StepId } from "../shared/onboard";

export class Quests {
  private praiseQ: string[] = [];
  private praiseT = 0;

  constructor(private b: Buddy, private ui: Overlay, private settings: () => Settings) {}

  get active() { return stepsActive(this.settings().firstSteps, Date.now()); }

  /** Called every tick: the sparkle button, while there's something left to try. */
  tick(ok: boolean) {
    const f = this.settings().firstSteps;
    const left = FIRST_STEPS.filter((x) => !f.done.includes(x.id));
    this.ui.setChip("steps", !ok || !this.active ? null : {
      // a ring that fills a third per step (a red number would read as an alert, not an invitation)
      icon: "sparkles", progress: Math.round(((FIRST_STEPS.length - left.length) / FIRST_STEPS.length) * 100), tip: `Try: ${left[0]?.title ?? ""}`,
      label: `${left.length} first step${left.length > 1 ? "s" : ""} to try. Click for the list, right-click to hide them`,
      fn: () => this.show(),
      alt: () => this.hide(),
    });
  }

  /** The list, as a bubble: what's done is ticked. */
  show(intro = false) {
    const f = this.settings().firstSteps;
    const rows = FIRST_STEPS.map((x) => {
      const done = f.done.includes(x.id);
      return `<li class="fs-row${done ? " done" : ""}"><span class="fs-tick">${done ? icon("check") : ""}</span><span><b>${x.title}</b><small>${x.how}</small></span></li>`;
    }).join("");
    const head = intro ? "Here I am! Three quick things to try:" : "Things to try with me:";
    this.ui.say(`${head}<ol class="fs-list">${rows}</ol>`, {
      html: true, ms: 0, key: "!steps", prio: intro ? PRIO.you : PRIO.normal, once: true,
      buttons: [{ label: "Got it", primary: true, fn: () => {} }, { label: "Hide these", fn: () => this.hide() }],
    });
  }

  /** Right after the welcome window (first run only). */
  async intro() {
    await this.b.play("wave", undefined, { force: true });
    if (this.active) this.show(true);
  }

  private hide() {
    void patchSettings((s) => { s.firstSteps = { ...s.firstSteps, off: true }; });
    this.ui.setChip("steps", null);
    setTimeout(() => this.ui.say("OK! Everything's under right-click → Help if you need it 👋", { ms: 3500 }), 250);
  }

  /** You just did one. */
  mark(id: StepId) {
    if (!this.active) return;
    const r = markStep(this.settings().firstSteps, id);
    if (!r.fresh) return;
    void patchSettings((s) => { s.firstSteps = r.f; });
    this.settings().firstSteps = r.f; // the chip updates now, not after the round trip
    this.praiseQ.push(FIRST_STEPS.find((x) => x.id === id)!.done);
    if (r.all) this.praiseQ.push("That's all three! You know me now. Everything else is under right-click → Help.");
    this.praiseSoon();
  }

  /** Say the queued "well done"s once the stage is clear (no bubble, no menu, not being dragged). */
  private praiseSoon() {
    if (this.praiseT) return;
    const started = performance.now();
    const step = () => {
      this.praiseT = 0;
      if (!this.praiseQ.length) return;
      const clear = !this.ui.bubbleVisible && !this.ui.menuOpen && !this.b.dragging;
      if (!clear && performance.now() - started < 90_000) { this.praiseT = window.setTimeout(step, 600); return; }
      const text = this.praiseQ.shift()!;
      const last = text.startsWith("That's all three");
      if (last) void this.b.play("celebrate", undefined, { force: true });
      else if (this.b.priority < 3) void this.b.play("hop");
      this.ui.say(text, { ms: last ? 6000 : 4200 });
      if (this.praiseQ.length) this.praiseT = window.setTimeout(step, last ? 6400 : 4600);
    };
    this.praiseT = window.setTimeout(step, 700);
  }
}
