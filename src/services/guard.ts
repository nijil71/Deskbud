// Focus guard: during a focus round, switching to something on your "distractions" list gets a
// gentle nudge from the buddy (never a block). Pure logic here; brain.ts does the talking.
//
// List entries:
//   "discord.exe"  → that program
//   "YouTube"      → a browser tab whose title mentions it, or a program with that friendly name
// Titles only count in browsers, so editing "youtube-api.ts" in your editor is never a distraction.

const BROWSERS = /^(msedge|chrome|firefox|brave|arc|opera|vivaldi|zen|librewolf|waterfox)\.exe$/i;

export const GUARD_DEFAULTS = ["YouTube", "Reddit", "Instagram", "Facebook", "TikTok", "Netflix", "Twitch"];

/** Which list entry this window matches, or null. `app` is the friendly name (see activity.appName). */
export function distraction(exe: string, title: string, app: string, list: string[]): string | null {
  const e = exe.toLowerCase();
  const t = title.toLowerCase();
  const browser = BROWSERS.test(e);
  for (const raw of list) {
    const w = raw.trim().toLowerCase();
    if (!w) continue;
    if (w.endsWith(".exe")) { if (w === e) return raw.trim(); continue; }
    if (!browser && app.toLowerCase() === w) return raw.trim();
    if (browser && wordIn(t, w)) return raw.trim();
  }
  return null;
}

/** `w` appears in `t` on word boundaries ("x" mustn't match "next", "reddit" may match "Reddit - Dive in"). */
function wordIn(t: string, w: string) {
  let i = t.indexOf(w);
  while (i >= 0) {
    const before = i === 0 ? " " : t[i - 1], after = i + w.length >= t.length ? " " : t[i + w.length];
    if (!/[\p{L}\p{N}]/u.test(before) && !/[\p{L}\p{N}]/u.test(after)) return true;
    i = t.indexOf(w, i + 1);
  }
  return false;
}

/**
 * When to speak up. A quick alt-tab through a distraction is fine (grace), you get one nudge per
 * visit, and a reminder if you're still there a while later. "5 more min" lets that one entry be.
 */
export class Guard {
  private on: { what: string; since: number; told: number } | null = null;
  private snoozed: Record<string, number> = {};
  graceMs: number;
  againMs: number;
  constructor(graceMs = 4000, againMs = 90_000) { this.graceMs = graceMs; this.againMs = againMs; }

  /** Call on every foreground change and every few seconds. Returns the entry to nudge about, or null. */
  check(what: string | null, now: number, focusing: boolean): string | null {
    if (!focusing || !what) { this.on = null; return null; }
    if ((this.snoozed[what] ?? 0) > now) { this.on = null; return null; }
    if (!this.on || this.on.what !== what) this.on = { what, since: now, told: 0 };
    const o = this.on;
    if (now - o.since < this.graceMs) return null;
    if (o.told && now - o.told < this.againMs) return null;
    o.told = now;
    return what;
  }

  snooze(what: string, ms: number, now: number) { this.snoozed[what] = now + ms; this.on = null; }
  /** A new focus round starts clean. */
  reset() { this.on = null; this.snoozed = {}; }
}
