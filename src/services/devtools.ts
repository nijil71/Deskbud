// Two small helpers for people who code with Claude Code:
//   · plan usage: how much of your Claude Pro / Max 5-hour window (and week) is used, from Claude
//     Code's own status line data (see src-tauri/src/cc.rs), with a heads-up near the limit
//   · loose ends: repos with work that only exists on this PC (see src-tauri/src/loose.rs)
// Pure helpers here are tested in tests/devtools.test.ts; brain.ts does the talking.

export interface Window { pct: number; resetsAt: number } // resetsAt: epoch ms
export interface Usage {
  at: number;
  five: Window | null;
  week: Window | null;
  /** estimated session spend in USD, when Claude Code sent it */
  cost: number | null;
  /** context window used, 0–100, when Claude Code sent it */
  context: number | null;
}

/** The host file's shape: { at, five_hour, seven_day, cost_usd?, context?: { pct } }. */
export function parseUsage(raw: any): Usage | null {
  if (!raw || typeof raw !== "object") return null;
  const win = (w: any): Window | null =>
    w && typeof w.pct === "number" ? { pct: w.pct, resetsAt: (Number(w.resets_at) || 0) * 1000 } : null;
  const cost = typeof raw.cost_usd === "number" && Number.isFinite(raw.cost_usd) ? raw.cost_usd : null;
  const context = raw.context && typeof raw.context.pct === "number" && Number.isFinite(raw.context.pct) ? raw.context.pct : null;
  const u = { at: Number(raw.at) || 0, five: win(raw.five_hour), week: win(raw.seven_day), cost, context };
  return u.five || u.week || u.cost != null || u.context != null ? u : null;
}

/** A window that has reset since Claude Code last reported it: nobody knows how much of the new one is
 *  used (Claude Code in an app or editor doesn't report), so it isn't shown as 0%. */
export function current(w: Window | null, now: number): Window | null {
  return w && !(w.resetsAt > 0 && now >= w.resetsAt) ? w : null;
}

const WINDOW_MS = 5 * 3600_000, DAY_MS = 24 * 3600_000;

/** What the last report still says about now: the week's figure for a day, a session's for one window. */
export function standing(u: Usage | null, now: number): Omit<Usage, "at"> {
  const age = u ? now - u.at : Infinity;
  const session = age < WINDOW_MS;
  return {
    five: current(u?.five ?? null, now),
    week: age < DAY_MS ? current(u?.week ?? null, now) : null,
    cost: session ? u!.cost : null,
    context: session ? u!.context : null,
  };
}

export type UsageNudge = { kind: "high" | "almost" | "reset"; pct: number; resetsAt: number } | null;

/**
 * Whether to say something about the 5-hour window. Once per window for each of: past 80 %
 * ("high"), past 95 % ("almost"), and a fresh window after a busy one ("reset"). `told` remembers
 * what was said, keyed by the window's reset time, so a restart doesn't repeat it.
 */
export function usageNudge(u: Usage | null, now: number, told: Set<string>): UsageNudge {
  if (!u?.five) return null;
  const w = u.five;
  if (w.resetsAt > 0 && now >= w.resetsAt) {
    // it reset since the last report; only worth a word if that window got busy
    const key = `reset:${w.resetsAt}`;
    if (w.pct >= 80 && !told.has(key) && now - w.resetsAt < 3 * 3600_000) { told.add(key); return { kind: "reset", pct: w.pct, resetsAt: w.resetsAt }; }
    return null;
  }
  for (const [kind, at] of [["almost", 95], ["high", 80]] as const) {
    const key = `${kind}:${w.resetsAt}`;
    if (w.pct >= at && !told.has(key)) {
      told.add(key);
      if (kind === "almost") told.add(`high:${w.resetsAt}`); // jumped straight past 80: one message
      return { kind, pct: w.pct, resetsAt: w.resetsAt };
    }
  }
  return null;
}

/** The fallback: an estimate from Claude Code's local logs (src-tauri/src/estimate.rs). */
export interface Estimate { active: boolean; started_at: number; resets_at: number; tokens: number; busiest: number; pct: number | null }

/** A running window, or null (none, or the window ended since it was computed). */
export function liveEstimate(e: Estimate | null, now: number): Estimate | null {
  return e && e.active && now < e.resets_at ? e : null;
}

export const clock = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
export function untilText(ms: number, now: number) {
  const m = Math.max(0, Math.round((ms - now) / 60_000));
  return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`;
}

export interface Repo { path: string; name: string; branch: string; dirty: number; ahead: number; unpushed_branch: boolean; other: string[]; stashes: number }

/** "3 changed · 2 to push · 1 stash" for one repo. */
export function looseText(r: Repo) {
  const parts: string[] = [];
  if (r.dirty) parts.push(`${r.dirty} changed`);
  if (r.ahead) parts.push(`${r.ahead} to push`);
  if (r.unpushed_branch) parts.push(`${r.branch} never pushed`);
  if (r.other.length) parts.push(r.other.length === 1 ? `branch ${r.other[0]} not pushed` : `${r.other.length} branches not pushed`);
  if (r.stashes) parts.push(`${r.stashes} stash${r.stashes > 1 ? "es" : ""}`);
  return parts.join(" · ");
}
