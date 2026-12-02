// Claude Code → buddy (events arrive from src-tauri/src/cc.rs via Claude Code hooks).
//   prompt → a session started working      stop → it finished      notify → it needs you
//   tool → it ran a tool (so it's past any permission prompt)        end → the session closed
// He only speaks up when it's useful: a task that ran a while, or Claude waiting on you.
// (No "you're in your editor" check: Claude Code often runs inside VS Code, so that hid everything.)
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { WaitMusic, waitChime, type WaitSound } from "./waitsound.ts";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "../ui/overlay";

/** `win`: the window the session runs in (terminal / editor), 0 if unknown (see cc.rs host_window) */
export interface ClaudeEvent { event: "prompt" | "stop" | "notify" | "tool" | "end"; project: string; session: string; message: string; ts: number; win?: number }

/** A session the buddy is counting: Claude is working on it, or waiting for you. */
export interface ClaudeSession { key: string; project: string; state: "working" | "waiting"; since: number; seen: number; win?: number }

interface Ctx {
  b: Buddy;
  ui: Overlay;
  dnd: () => boolean;
  /** the session count changed (refresh the open menu) */
  changed?: () => void;
  /** sessions whose permission request is already in the buddy's bubble (inbox.ts): no second alert */
  asking?: () => Set<string>;
  /** the foreground window's handle (0 if unknown) */
  fg?: () => number;
  /** the waiting sound setting */
  sound?: () => WaitSound;
  /** no sound right now: a call, quiet mode, shh, locked */
  hush?: () => boolean;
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
  private wins = new Map<string, number>(); // session → its window

  /** The session's window. The one seen at a prompt wins: you were typing in it. */
  windowOf(key: string) { return this.wins.get(key) ?? 0; }

  handle(e: ClaudeEvent): { kind: "done" | "needs"; dur?: number } | null {
    const key = e.session || e.project;
    if (e.win && (e.event === "prompt" || !this.wins.has(key))) this.wins.set(key, e.win);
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
      this.started.delete(key); this.live.delete(key); this.stoppedAt.delete(key); this.wins.delete(key);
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
    for (const s of this.live.values()) s.win = this.wins.get(s.key) ?? 0;
    return [...this.live.values()].sort((a, b) => (a.state === b.state ? a.since - b.since : a.state === "waiting" ? -1 : 1));
  }

  counts(now = Date.now()) {
    const all = this.sessions(now);
    const waiting = all.filter((s) => s.state === "waiting").length;
    return { working: all.length - waiting, waiting };
  }
}

/** After this long waiting while you're in another window, the waiting sound plays. */
export const WAIT_SOUND_AFTER = 2 * 60_000;
/** Waiting music gives up after this long (it's a nudge, not a siren). */
const MUSIC_MAX = 3 * 60_000;

/** Pure decision logic (unit-tested): should a "Claude is waiting" sound play right now? */
export class WaitAlarm {
  private waiting = new Map<string, { since: number; win: number; acked: boolean; sounded: number }>();

  /** Claude finished or needs you in this session: it's waiting from `ts`. */
  wait(key: string, ts: number, win: number) {
    if (!this.waiting.has(key)) this.waiting.set(key, { since: ts, win, acked: false, sounded: 0 });
  }
  /** It's busy again or gone (prompt, tool, end): nothing to wait for. */
  clear(key: string) { this.waiting.delete(key); }
  /** You saw it (clicked the bubble, went to its window). */
  ack(key: string) { const w = this.waiting.get(key); if (w) w.acked = true; }

  decide(now: number, fg: number, kind: WaitSound, hush: boolean): { play: "none" | "chime" | "music"; key?: string } {
    // being in the session's window is answering it
    for (const w of this.waiting.values()) if (fg && w.win && fg === w.win) w.acked = true;
    if (kind === "off" || hush) return { play: "none" };
    const due = [...this.waiting.entries()].filter(([, w]) => !w.acked && now - w.since >= WAIT_SOUND_AFTER).sort((a, b) => a[1].since - b[1].since)[0];
    if (!due) return { play: "none" };
    const [key, w] = due;
    if (kind === "chime") {
      if (w.sounded) return { play: "none" };
      w.sounded = now;
      return { play: "chime", key };
    }
    if (!w.sounded) w.sounded = now;
    if (now - w.sounded > MUSIC_MAX) { w.acked = true; return { play: "none" }; }
    return { play: "music", key };
  }
}

/** "2 working · 1 needs you", or "" when nothing is live. */
export function countLabel(c: { working: number; waiting: number }) {
  return [c.working ? `${c.working} working` : "", c.waiting ? `${c.waiting} need${c.waiting > 1 ? "" : "s"} you` : ""].filter(Boolean).join(" · ");
}

/** Bring a session's terminal / editor to the front. Says so if it can't. */
export function goToSession(ui: Overlay, win: number) {
  if (!win) { ui.say("I don't know which window that session is in 🤔", { ms: 2800 }); return; }
  invoke<boolean>("window_focus", { id: win }).then((ok) => {
    if (!ok) ui.say("That window seems to be gone 🤔", { ms: 2800 });
  }).catch(() => ui.say("Couldn't switch to it 😕", { ms: 2500 }));
}

export async function setupClaude(c: Ctx): Promise<ClaudeWatcher> {
  const w = new ClaudeWatcher();
  const alarm = new WaitAlarm();
  const music = new WaitMusic();
  let last = "";
  await listen<ClaudeEvent>("claude-event", ({ payload: e }) => {
    const key = e.session || e.project;
    const r = w.handle(e);
    if (e.event === "prompt" || e.event === "tool" || e.event === "end") alarm.clear(key);
    if (r) alarm.wait(key, e.ts, w.windowOf(key));
    const label = countLabel(w.counts());
    if (label !== last) { last = label; c.changed?.(); }
    if (!r || c.dnd()) return;
    if (r.kind === "needs" && c.asking?.().has(e.session)) return;
    const where = e.project ? ` in <b>${esc(e.project)}</b>` : "";
    const win = w.windowOf(key);
    const go = win ? [{ label: "Go to it", primary: true, fn: () => { alarm.ack(key); goToSession(c.ui, win); } }] : [];
    if (r.kind === "done") {
      c.b.play("celebrate", undefined, { force: true });
      c.ui.say(`✅ Claude finished${where}<br><small>took ${fmtDur(r.dur ?? 0)}</small>`, { html: true, ms: 12_000, buttons: go.length ? [...go, { label: "OK", fn: () => alarm.ack(key) }] : undefined });
    } else {
      c.b.play("holdSign", { text: "Claude!", dur: 3.5 }, { force: true });
      const msg = e.message && !/waiting for your input/i.test(e.message) ? `<br><small>${esc(e.message.slice(0, 120))}</small>` : "";
      c.ui.say(`🔔 Claude needs you${where}${msg}`, { html: true, ms: 0, buttons: [...go, { label: "OK", primary: !go.length, fn: () => alarm.ack(key) }] });
    }
  });
  // the waiting sound: checked every 2 s
  setInterval(() => {
    const d = alarm.decide(Date.now(), c.fg?.() ?? 0, c.sound?.() ?? "off", c.dnd() || !!c.hush?.());
    if (d.play === "chime") waitChime();
    if (d.play === "music") music.start(); else if (music.playing) music.stop();
  }, 2000);
  return w;
}
