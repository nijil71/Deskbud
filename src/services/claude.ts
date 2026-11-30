// Claude Code → buddy (events arrive from src-tauri/src/cc.rs via Claude Code hooks).
//   prompt → a session started working      stop → it finished      notify → it needs you
//   tool → it ran a tool (so it's past any permission prompt)        end → the session closed
// He only speaks up when it's useful: a task that ran a while, or Claude waiting on you.
// (No "you're in your editor" check: Claude Code often runs inside VS Code, so that hid everything.)
import { listen } from "@tauri-apps/api/event";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "../ui/overlay";

export interface ClaudeEvent { event: "prompt" | "stop" | "notify" | "tool" | "end"; project: string; session: string; message: string; ts: number }

/** A session the buddy is counting: Claude is working on it, or waiting for you. */
export interface ClaudeSession { key: string; project: string; state: "working" | "waiting"; since: number; seen: number }

interface Ctx {
  b: Buddy;
  ui: Overlay;
  dnd: () => boolean;
  /** the session count changed (refresh the open menu) */
  changed?: () => void;
  /** sessions whose permission request is already in the buddy's bubble (inbox.ts): no second alert */
  asking?: () => Set<string>;
}

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const LONG_TASK_MS = 25_000;
/** A session we haven't heard from in this long was probably killed without a SessionEnd. */
const STALE_MS = 3 * 3600_000;

export function fmtDur(ms: number) {
  const s = Math.round(ms / 1000);
  return s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s` : `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
}

/** Pure decision logic (unit-tested): what should the buddy do with this event? */
export class ClaudeWatcher {
  private started = new Map<string, number>(); // session → when the current task began
  private stoppedAt = new Map<string, number>(); // session → when it last finished
  private live = new Map<string, ClaudeSession>(); // working or waiting right now

  handle(e: ClaudeEvent): { kind: "done" | "needs"; dur?: number } | null {
    const key = e.session || e.project;
    const cur = this.live.get(key);
    if (cur) cur.seen = e.ts;
    if (e.event === "prompt") {
      this.started.set(key, e.ts);
      this.live.set(key, { key, project: e.project, state: "working", since: e.ts, seen: e.ts });
      return null;
    }
    if (e.event === "tool") {
      // Approved (or never asked): back to work. A tool call we never saw a prompt for still means it's working.
      if (cur?.state === "waiting") { cur.state = "working"; cur.since = e.ts; }
      else if (!cur) this.live.set(key, { key, project: e.project, state: "working", since: e.ts, seen: e.ts });
      return null;
    }
    if (e.event === "end") {
      this.started.delete(key); this.live.delete(key); this.stoppedAt.delete(key);
      return null;
    }
    if (e.event === "stop") {
      const t0 = this.started.get(key);
      this.started.delete(key);
      this.live.delete(key);
      this.stoppedAt.set(key, e.ts);
      const dur = t0 !== undefined ? e.ts - t0 : 0;
      return dur >= LONG_TASK_MS ? { kind: "done", dur } : null;
    }
    if (e.event === "notify") {
      // "waiting for your input" fires ~1 min after a stop we already announced: skip it.
      const idle = /waiting for your input/i.test(e.message);
      const last = this.stoppedAt.get(key);
      if (idle && last !== undefined && e.ts - last < 5 * 60_000) return null;
      // A permission prompt or question mid-task: count it. The idle reminder alerts but isn't a live task.
      if (!idle) {
        if (cur) { cur.state = "waiting"; cur.since = e.ts; }
        else this.live.set(key, { key, project: e.project, state: "waiting", since: e.ts, seen: e.ts });
      }
      return { kind: "needs" };
    }
    return null;
  }

  get working() { return this.started.size; }

  /** Live sessions, the ones waiting for you first. Forgets sessions silent for 3 h. */
  sessions(now = Date.now()): ClaudeSession[] {
    for (const [k, s] of this.live) if (now - s.seen > STALE_MS) this.live.delete(k);
    return [...this.live.values()].sort((a, b) => (a.state === b.state ? a.since - b.since : a.state === "waiting" ? -1 : 1));
  }

  counts(now = Date.now()) {
    const all = this.sessions(now);
    const waiting = all.filter((s) => s.state === "waiting").length;
    return { working: all.length - waiting, waiting };
  }
}

/** "2 working · 1 needs you", or "" when nothing is live. */
export function countLabel(c: { working: number; waiting: number }) {
  return [c.working ? `${c.working} working` : "", c.waiting ? `${c.waiting} need${c.waiting > 1 ? "" : "s"} you` : ""].filter(Boolean).join(" · ");
}

export async function setupClaude(c: Ctx): Promise<ClaudeWatcher> {
  const w = new ClaudeWatcher();
  let last = "";
  await listen<ClaudeEvent>("claude-event", ({ payload: e }) => {
    const r = w.handle(e);
    const label = countLabel(w.counts());
    if (label !== last) { last = label; c.changed?.(); }
    if (!r || c.dnd()) return;
    if (r.kind === "needs" && c.asking?.().has(e.session)) return;
    const where = e.project ? ` in <b>${esc(e.project)}</b>` : "";
    if (r.kind === "done") {
      c.b.play("celebrate", undefined, { force: true });
      c.ui.say(`✅ Claude finished${where}<br><small>took ${fmtDur(r.dur ?? 0)}</small>`, { html: true, ms: 12_000 });
    } else {
      c.b.play("holdSign", { text: "Claude!", dur: 3.5 }, { force: true });
      const msg = e.message && !/waiting for your input/i.test(e.message) ? `<br><small>${esc(e.message.slice(0, 120))}</small>` : "";
      c.ui.say(`🔔 Claude needs you${where}${msg}`, { html: true, ms: 0, buttons: [{ label: "OK", primary: true, fn: () => {} }] });
    }
  });
  return w;
}
