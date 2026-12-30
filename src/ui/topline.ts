// The card at the top of the right-click menu: only while something is happening that you may want to act on
// right now. Pure, so it's tested (features.test.ts). main.ts adds the buttons that go with it.

export interface TopInput {
  inCall: boolean;
  micMuted: boolean;
  /** the next meeting; `mins` until it starts (0 or less: it has), `at` as a clock time */
  meeting: { title: string; mins: number; at: string } | null;
}

export interface TopLine { about: "call" | "mic" | "meeting"; title: string; small?: string }

export function topLine({ inCall, micMuted, meeting: m }: TopInput): TopLine | null {
  // the microphone first: talking to nobody, or being heard when you think you aren't, can't wait
  if (inCall) return { about: "call", title: "You're in a call", small: micMuted ? "Nobody hears you: your mic is off" : undefined };
  if (micMuted) return { about: "mic", title: "Your mic is off" };
  if (m && m.mins <= 60) return { about: "meeting", title: m.title, small: m.mins <= 0 ? `Started at ${m.at}` : `In ${m.mins} min, at ${m.at}` };
  return null;
}
