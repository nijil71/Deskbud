// Speech bubbles with buttons, in order of how much they matter (SayOpts.prio, used by ui/overlay.ts).

/** How much a bubble with buttons matters (SayOpts.prio). A new one takes the screen only from one that
 *  matters as much or less; that one waits and comes back when the new one is answered. Nothing with
 *  buttons is silently lost, and a water reminder never covers Claude asking for permission. */
export const PRIO = {
  /** tips, news, "I drew a comic", update offers, "Claude finished" */
  low: 1,
  /** the default */
  normal: 2,
  /** focus rounds: break coming, break over, back to work */
  focus: 3,
  /** a meeting about to start */
  meeting: 4,
  /** someone (Claude, a script) is waiting for your answer */
  ask: 5,
  /** something you just asked for from the menu: always shows at once */
  you: 9,
} as const;
