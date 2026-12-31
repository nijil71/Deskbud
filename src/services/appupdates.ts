// "6 apps have updates": what winget would update (src-tauri/src/apps.rs lists and updates), when to
// look and when to say so. The rules are pure so tests/appupdates.test.ts can run them; the watcher
// takes its invoke and clock from outside.

export interface AppUpdate { name: string; id: string; version: string; available: string; }

/** Look again after this long (winget refreshes its catalogue, a few seconds of work). */
export const EVERY = 6 * 3600_000;
/** The first look waits until you've settled in. */
export const FIRST = 3 * 60_000;
/** Point at new updates at most this often: some app always has one. */
export const NUDGE_GAP = 72 * 3600_000;

const key = (u: AppUpdate) => `${u.id}@${u.available}`;

/** The updates you haven't skipped (a skip lasts until a newer version comes out). */
export function pendingUpdates(list: AppUpdate[], skip: Record<string, string>): AppUpdate[] {
  return list.filter((u) => skip[u.id] !== u.available);
}

/** The updates that weren't there the last time he told you. */
export function newSince(list: AppUpdate[], seen: string[]): AppUpdate[] {
  const s = new Set(seen);
  return list.filter((u) => !s.has(key(u)));
}

/** "Notion", not "Notion 7.7.1": winget names often end in the installed version. */
export function appName(u: AppUpdate): string {
  const n = u.name.replace(/\s+v?\d+(\.\d+)+(\s*\((x64|x86|64-bit|32-bit|64 bit)\))?$/i, "").trim();
  return n || u.id;
}

/** "3 apps have updates: Git, Node.js and Notion" (up to three names). */
export function updatesLine(list: AppUpdate[]): string {
  const names = list.slice(0, 3).map(appName);
  const rest = list.length - names.length;
  const named = rest > 0 ? `${names.join(", ")} and ${rest} more` : names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names.at(-1)}` : names[0] ?? "";
  return list.length === 1 ? `${named} has an update` : `${list.length} apps have updates: ${named}`;
}

export interface UpdCtx {
  /** the list section entry is on (Settings → Him → Updates → Look for app updates) */
  on(): boolean;
  skip(): Record<string, string>;
  /** you're here and the PC isn't locked */
  active(): boolean;
  mayTalk(): boolean;
  list(): Promise<AppUpdate[]>;
  tell(news: AppUpdate[], all: AppUpdate[]): void;
  changed(): void;
  /** remembered between runs: which updates he already mentioned, and when */
  load(): { seen: string[]; nudged: number };
  save(v: { seen: string[]; nudged: number }): void;
}

export class AppUpdateWatch {
  all: AppUpdate[] = [];
  error = "";
  private next: number;
  private busy = false;
  private c: UpdCtx;

  constructor(c: UpdCtx, now = Date.now()) { this.c = c; this.next = now + FIRST; }

  /** What's waiting, minus what you skipped (empty while switched off). */
  get pending(): AppUpdate[] { return this.c.on() ? pendingUpdates(this.all, this.c.skip()) : []; }

  /** Look again soon (after updating, or switched back on). */
  soon(now = Date.now()) { this.next = now; }

  /** Drop one from the list without asking winget (it was just updated). */
  done(id: string) { this.all = this.all.filter((u) => u.id !== id); this.c.changed(); }

  async tick(now = Date.now()) {
    if (!this.c.on()) {
      if (this.all.length) { this.all = []; this.c.changed(); }
      return;
    }
    if (!this.busy && now >= this.next && this.c.active()) {
      this.busy = true;
      try {
        this.all = await this.c.list();
        this.error = "";
      } catch (e) {
        this.error = String(e);
      } finally {
        this.busy = false;
        this.next = now + EVERY;
      }
      this.c.changed();
    }
    this.nudge(now);
  }

  /** New updates since the last time, at a good moment, at most once every 3 days. */
  private nudge(now: number) {
    const st = this.c.load();
    const pending = this.pending;
    const news = newSince(pending, st.seen);
    // nudged 0 = never told you yet
    if (!news.length || (st.nudged && now - st.nudged < NUDGE_GAP) || !this.c.mayTalk()) return;
    this.c.save({ seen: pending.map(key), nudged: now });
    this.c.tell(news, pending);
  }
}
