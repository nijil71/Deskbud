// One break about once an hour instead of four reminders each on its own clock. He acts it out (stretches,
// drinks, looks far away) and asks nothing. Pure helpers, so they can be unit-tested.

export type BreakKind = "stretch" | "water" | "eyes" | "posture";

/** the order he does them in: up and moving first, the quiet 20 seconds last */
const ORDER: BreakKind[] = ["posture", "stretch", "water", "eyes"];
/** the choices in Settings (minutes) */
export const BREAK_EVERY = [30, 45, 60, 90, 120];
export const BREAK_DEFAULT = 60;

/** What one break is made of: everything you left switched on. */
export const breakParts = (on: Record<BreakKind, { on: boolean }>): BreakKind[] => ORDER.filter((k) => on[k]?.on);

/** Settings from before there was one interval: an interval you picked yourself still counts (the shortest
 *  one, on the nearest choice, never under half an hour); the old defaults become the new one. */
export function breakEveryFrom(old: Partial<Record<BreakKind, { on: boolean; every: number }>> | undefined): number {
  const was: Record<BreakKind, number> = { water: 60, stretch: 50, eyes: 20, posture: 45 };
  const picked = ORDER.filter((k) => old?.[k]?.on && Number.isFinite(old[k]!.every) && old[k]!.every !== was[k]).map((k) => old![k]!.every);
  if (!picked.length) return BREAK_DEFAULT;
  const want = Math.min(...picked);
  return BREAK_EVERY.reduce((a, b) => (Math.abs(b - want) < Math.abs(a - want) ? b : a));
}

/** Did you take it? Away from the keyboard for a minute, within ten minutes of his break. */
export const tookBreak = (sinceBreak: number, idleMs: number) => sinceBreak < 10 * 60_000 && idleMs >= 60_000 && idleMs <= sinceBreak + 60_000;
