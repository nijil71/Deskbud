// GitHub alerts, the live part: look at GitHub every few minutes (through gh.rs) and hand what
// changed to the buddy at a good moment. The rules (what counts as news) are in github.ts.
import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { ghDiff, ghTodo, parseSnap, type GhAlert, type GhSnap, type GhTodo } from "./github";
import type { Settings } from "../shared/settings";

const EVERY = 3 * 60_000;
/** not signed in / offline: try again less often */
const AFTER_ERROR = 15 * 60_000;
/** news older than this isn't news any more */
const STALE = 2 * 3600_000;

export interface GhCtx {
  settings(): Settings;
  /** worth asking GitHub now (you're here, the PC isn't locked) */
  active(): boolean;
  /** a good moment to speak (not in a call or focus round, not quiet, no bubble showing) */
  mayTalk(): boolean;
  tell(a: GhAlert): void;
  changed(): void;
}

export class GitHubWatch {
  snap: GhSnap | null = null;
  error = "";
  private next = 0;
  private busy = false;
  private queue: { a: GhAlert; at: number }[] = [];

  constructor(private c: GhCtx) {}

  /** Things waiting for you (menu), empty while off. */
  get todo(): GhTodo[] { return this.c.settings().github.on ? ghTodo(this.snap) : []; }

  /** Every scheduler tick (20 s). */
  async tick(now = Date.now()) {
    this.flush(now);
    if (!this.c.settings().github.on) {
      if (this.snap || this.queue.length) { this.snap = null; this.queue = []; this.c.changed(); }
      return;
    }
    if (this.busy || now < this.next || !this.c.active()) return;
    this.busy = true;
    try {
      const raw = await invoke("gh_snapshot", { folders: this.c.settings().looseEnds.folders });
      const s = parseSnap(raw);
      if (!s) throw new Error("GitHub sent something unexpected");
      for (const a of ghDiff(this.snap, s)) {
        this.queue = this.queue.filter((q) => !(q.a.key === a.key && q.a.kind === a.kind));
        this.queue.push({ a, at: now });
        // an automation may wait for it (auto.rs), whether or not it's a good moment to talk
        const on = /^(ci|main)-failed$/.test(a.kind) ? "ci_fail" : a.kind === "review" ? "review" : "";
        if (on) void emit("auto:event", { on, what: on === "review" ? `${a.who || "Someone"} asked for your review: ${a.title} (${a.repo}).` : `Checks failed: ${a.title || a.branch || ""} (${a.repo}).` });
      }
      this.snap = s;
      this.error = "";
      this.next = now + EVERY;
    } catch (e) {
      this.error = String(e);
      this.next = now + AFTER_ERROR;
    } finally {
      this.busy = false;
    }
    this.c.changed();
    this.flush(now);
  }

  /** Look again soon (Settings changed, you signed in). */
  soon() { this.next = 0; }

  /** One piece of news at a time, at a good moment. */
  private flush(now: number) {
    this.queue = this.queue.filter((q) => now - q.at < STALE);
    if (!this.queue.length || !this.c.mayTalk()) return;
    // failures first: they're what you'd want to hear about
    this.queue.sort((x, y) => Number(/fail|changes/.test(y.a.kind)) - Number(/fail|changes/.test(x.a.kind)));
    this.c.tell(this.queue.shift()!.a);
  }
}
