// How often he may start something himself (voice.ts). Pure, so tests/calm.test.ts can run it.
import type { Settings } from "../shared/settings";

/** unprompted bubbles an hour, by mode */
export const BUDGET = { quiet: 0, work: 2, chill: 5 } as const;

/** Is there room for one more this hour? `chat`: small talk, which leaves the last place free. */
export function roomFor(sent: { chat: boolean }[], mode: Settings["mode"], chat: boolean): boolean {
  const max = BUDGET[mode];
  return sent.length < max && (!chat || sent.filter((s) => s.chat).length < max - 1);
}
