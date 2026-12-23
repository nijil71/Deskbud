// The two lines at the top of the right-click menu: the one thing worth knowing right now. Pure, so
// it's tested (features.test.ts). main.ts adds the button that goes with it.

export interface TopInput {
  /** a focus round or break: the time left as "18:42" */
  focus: { work: boolean; paused: boolean; left: string } | null;
  inCall: boolean;
  micMuted: boolean;
  /** the next meeting; `mins` until it starts (0 or less: it has), `at` as a clock time */
  meeting: { title: string; mins: number; at: string; today: boolean } | null;
  /** he's quiet: until when, or "" for until you say */
  quiet: string | null;
  calendar: boolean;
  green: boolean;
  greeting: string;
}

export interface TopLine { about: "focus" | "call" | "meeting" | "quiet" | "hello"; title: string; status: string }

export function topLine(i: TopInput): TopLine {
  const m = i.meeting;
  if (i.focus) return { about: "focus", title: i.focus.work ? (i.focus.paused ? "Focus paused" : "Focusing") : i.focus.paused ? "Break paused" : "On a break", status: `${i.focus.left} left` };
  // in a call, only a meeting about to start matters more
  if (i.inCall && !(m && m.mins > 0 && m.mins <= 10)) return { about: "call", title: "You're in a call", status: i.micMuted ? "Your mic is muted" : "Your mic is on" };
  if (m && m.mins <= 60) return { about: "meeting", title: m.title, status: m.mins <= 0 ? `Started at ${m.at}` : `In ${m.mins} min, at ${m.at}` };
  if (i.quiet !== null) return { about: "quiet", title: "Keeping quiet", status: i.quiet ? `Until ${i.quiet}` : "Until you say so" };
  return { about: "hello", title: i.greeting, status: m?.today ? `Free until ${m.at}` : i.calendar ? "No more meetings today" : i.green ? "Keeping you green" : "Keep Teams green is off" };
}
