// Claude Code → buddy (events arrive from src-tauri/src/cc.rs via Claude Code hooks).
//   prompt → a session started working      stop → it finished      notify → it needs you
//   tool → it ran a tool (so it's past any permission prompt)        end → the session closed
// He only speaks up when it's useful: a task that ran a while, or Claude waiting on you.
// (No "you're in your editor" check: Claude Code often runs inside VS Code, so that hid everything.)
import { PRIO } from "../ui/prio.ts";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { wentTo, type Went } from "./agents.ts";
import { WaitMusic, waitChime, type WaitSound } from "./waitsound.ts";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "../ui/overlay";

/** What a session is doing, in one word (cc.rs `activity`), plus "think": between tools, Claude is
 *  writing its next step. */
export type Act = "think" | "read" | "search" | "edit" | "plan" | "web" | "agent" | "test" | "build" | "install" | "git" | "run" | "tool";
const ACTS = new Set<string>(["think", "read", "search", "edit", "plan", "web", "agent", "test", "build", "install", "git", "run", "tool"]);

/** `win`: the window the session runs in (terminal / editor), 0 if unknown (see cc.rs host_window).
 *  `act`: for "pre" (about to use a tool) and "tool" (just used one), what kind of tool. */
export interface ClaudeEvent { event: "prompt" | "stop" | "notify" | "pre" | "tool" | "end"; project: string; session: string; message: string; ts: number; win?: number; act?: string;
  /** for "pre" and "tool": the tool, a fingerprint of the call (cc.rs `call_id`), and the helper inside the session that made it (none: the session itself) */
  tool?: string; call?: string; sub?: string;
  /** the app it came from: "claude", "codex" or "cursor" (none: Claude) */
  agent?: string;
  /** the Claude app's id for the session (none: it runs in a terminal or an editor) */
  host?: string }

const agentName = (a?: string) => (a === "codex" ? "Codex" : a === "cursor" ? "Cursor" : "Claude");

/** Claude asks before a call it started: other calls it started along with it begin within this long. */
const BATCH_MS = 6000;
/**
 * Does this event mean a request was answered (in Claude Code itself)? The call it was about has run,
 * or whoever asked went on to a new step. Other calls running beside it say nothing: Claude keeps
 * working on those while it waits for you. Pure (unit-tested).
 */
export function answeredBy(ask: { ts: number; call?: string; tool?: string; sub?: string }, e: ClaudeEvent): boolean {
  if (e.event === "end") return true;
  if (e.ts < ask.ts) return false;
  // the session's own turn moved on; an agent working in the background may still be waiting
  if (e.event === "stop" || e.event === "prompt") return !ask.sub;
  if ((e.sub ?? "") !== (ask.sub ?? "")) return false;
  // Codex and Cursor don't say which call ran: something did, so it's past the question
  if (e.event === "tool" && !e.tool && !e.call) return true;
  if (e.event === "tool") return ask.call ? e.call === ask.call : e.tool === ask.tool;
  return e.event === "pre" && e.ts - ask.ts > BATCH_MS;
}

/** A session the buddy is counting: Claude is working on it, or waiting for you. `act` is what it's
 *  doing right now, since `actAt`. */
export interface ClaudeSession { key: string; project: string; state: "working" | "waiting"; since: number; seen: number; win?: number; host?: string; act: Act; actAt: number }

/** A little helper beside the buddy, for a session he isn't acting out himself. */
export interface HelperView { key: string; project: string; state: "working" | "waiting" | "done"; act: Act; win: number; host?: string }

/** A helper whose session finished stays this long, cheering, before it leaves. */
export const DONE_SHOW_MS = 12_000;

/** Plain words for an activity (tooltips, the sessions list). */
export const ACT_WORDS: Record<Act, string> = {
  think: "thinking", read: "reading files", search: "searching the code", edit: "editing code", plan: "planning",
  web: "reading the web", agent: "briefing a helper", test: "running tests", build: "building", install: "installing packages",
  git: "using git", run: "running a command", tool: "using a tool",
};

interface Ctx {
  b: Buddy;
  ui: Overlay;
  /** Quiet mode (or Quiet for a while): "finished" waits for you to look; "needs you" still comes */
  quiet: () => boolean;
  /** the session count changed (refresh the open menu) */
  changed?: () => void;
  /** sessions whose permission request is already in the buddy's bubble (inbox.ts): no second alert */
  asking?: () => Set<string>;
  /** the foreground window's handle (0 if unknown) */
  fg?: () => number;
  /** ms since you last touched the mouse or keyboard */
  idleMs?: () => number;
  /** the waiting sound setting */
  sound?: () => WaitSound;
  /** no sound right now: a call, quiet mode, shh, locked */
  hush?: () => boolean;
  /** the little helpers beside the buddy, one per session he isn't acting out (ui/helpers.ts) */
  helpers?: { update(list: HelperView[], go: (h: HelperView) => void): void };
  /** any Claude Code event arrived (the brain starts acting it out without waiting for his next idea) */
  onActivity?: () => void;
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
  private projects = new Map<string, string>(); // session → its project
  private live = new Map<string, ClaudeSession>(); // working or waiting right now
  private wins = new Map<string, number>(); // session → its window
  private hosts = new Map<string, string>(); // session → the Claude app's id for it
  private open = new Map<string, Map<string, ClaudeEvent>>(); // session → its calls that haven't finished
  private asks = new Map<string, ClaudeEvent>(); // session → the call it's waiting for you about, if known
  /** sessions that finished lately (for their helper's little cheer) */
  private finished = new Map<string, { project: string; ts: number }>();
  /** the session the buddy himself acts out; sticks until it stops, so he doesn't flit between them */
  private leadKey = "";

  /** The session's window. The one seen at a prompt wins: you were typing in it. */
  windowOf(key: string) { return this.wins.get(key) ?? 0; }
  /** The Claude app's id for the session; undefined outside the app. */
  hostOf(key: string) { return this.hosts.get(key); }

  private setAct(s: ClaudeSession, act: string | undefined, ts: number) {
    const a = (act && ACTS.has(act) ? act : "tool") as Act;
    if (s.act !== a) { s.act = a; s.actAt = ts; }
  }

  handle(e: ClaudeEvent): { kind: "done" | "needs"; dur?: number } | null {
    const key = e.session || e.project;
    if (e.win && (e.event === "prompt" || !this.wins.has(key))) this.wins.set(key, e.win);
    if (e.host) this.hosts.set(key, e.host);
    if (e.project) this.projects.set(key, e.project);
    const cur = this.live.get(key);
    if (cur) cur.seen = e.ts;
    if (e.event === "prompt" || e.event === "stop" || e.event === "end") this.open.delete(key);
    else if (e.call && e.event === "pre") {
      if (!this.open.has(key)) this.open.set(key, new Map());
      this.open.get(key)!.set(e.call, e);
    } else if (e.call && e.event === "tool") this.open.get(key)?.delete(e.call);
    const ask = this.asks.get(key);
    if (cur?.state === "waiting" && ask && !answeredBy(ask, e)) {
      // something else it runs meanwhile, or an agent of its own still waiting: it still needs you
      if (e.event === "pre" || e.event === "tool") return null;
    } else if (e.event !== "notify") this.asks.delete(key);
    if (e.event === "prompt") {
      this.started.set(key, e.ts);
      this.finished.delete(key);
      this.live.set(key, { key, project: e.project, state: "working", since: e.ts, seen: e.ts, act: "think", actAt: e.ts });
      return null;
    }
    if (e.event === "tool" || e.event === "pre") {
      // Approved (or never asked): back to work. A tool call we never saw a prompt for still means it's working.
      // A "pre" while waiting is the next tool: its own permission prompt (if any) comes after it.
      let s = cur;
      // The pre-tool hook runs in the background, so its line can land after a later one (the
      // permission prompt it came before): older than what we know is stale, never "back to work".
      if (s && e.ts < Math.max(s.since, s.actAt)) return null;
      if (s?.state === "waiting") { s.state = "working"; s.since = e.ts; }
      else if (!s) { s = { key, project: e.project, state: "working", since: e.ts, seen: e.ts, act: "think", actAt: e.ts }; this.live.set(key, s); this.finished.delete(key); }
      // about to use a tool: that's what it's doing. Just used one: it's thinking about the next step.
      this.setAct(s, e.event === "pre" ? e.act : "think", e.ts);
      return null;
    }
    if (e.event === "end") {
      this.started.delete(key); this.live.delete(key); this.stoppedAt.delete(key); this.wins.delete(key); this.hosts.delete(key); this.finished.delete(key); this.projects.delete(key);
      if (this.leadKey === key) this.leadKey = "";
      return null;
    }
    if (e.event === "stop") {
      const t0 = this.started.get(key);
      this.started.delete(key);
      this.live.delete(key);
      this.stoppedAt.set(key, e.ts);
      // the buddy celebrates his own session himself; a helper's gets a little cheer
      if (this.leadKey === key) this.leadKey = "";
      else if (cur) this.finished.set(key, { project: cur.project, ts: e.ts });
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
        // which call it's about: the latest unfinished one of the tool the message names
        const about = [...(this.open.get(key)?.values() ?? [])].filter((o) => o.tool && e.message.includes(o.tool)).sort((a, b) => b.ts - a.ts)[0];
        // (counted from the message: calls started along with it have begun by then)
        if (about) this.asks.set(key, { ...about, ts: Math.max(about.ts, e.ts - BATCH_MS) }); else this.asks.delete(key);
        if (cur) { cur.state = "waiting"; cur.since = e.ts; }
        else this.live.set(key, { key, project: e.project, state: "waiting", since: e.ts, seen: e.ts, act: "think", actAt: e.ts });
      }
      return { kind: "needs" };
    }
    return null;
  }

  get working() { return this.started.size; }

  /** Is it waiting for an answer from you right now? */
  isWaiting(key: string) { return this.live.get(key)?.state === "waiting"; }
  /** The only live session in its window (a window can hold several, in tabs). */
  aloneIn(win: number, key: string) { return ![...this.live.keys()].some((k) => k !== key && this.windowOf(k) === win); }

  /** Since then: the projects Claude finished in, and the ones where it's waiting for you now. */
  news(since: number): { done: string[]; waiting: string[] } {
    const waiting = this.sessions().filter((s) => s.state === "waiting").map((s) => s.project || "Claude");
    const done = [...this.stoppedAt].filter(([k, ts]) => ts >= since && !this.live.has(k)).map(([k]) => this.projects.get(k) || "Claude");
    return { done: [...new Set(done)], waiting: [...new Set(waiting)] };
  }

  /** When a session last finished (0: none yet). */
  get lastStopAt() { return Math.max(0, ...this.stoppedAt.values()); }

  /** Live sessions, the ones waiting for you first. Forgets sessions silent for 3 h. */
  sessions(now = Date.now()): ClaudeSession[] {
    for (const [k, s] of this.live) if (now - s.seen > STALE_MS) this.live.delete(k);
    for (const s of this.live.values()) { s.win = this.wins.get(s.key) ?? 0; s.host = this.hosts.get(s.key); }
    return [...this.live.values()].sort((a, b) => (a.state === b.state ? a.since - b.since : a.state === "waiting" ? -1 : 1));
  }

  counts(now = Date.now()) {
    const all = this.sessions(now);
    const waiting = all.filter((s) => s.state === "waiting").length;
    return { working: all.length - waiting, waiting };
  }

  /** The session the buddy acts out: the one he's on until it stops, else the latest active one. */
  lead(now = Date.now()): ClaudeSession | null {
    const all = this.sessions(now);
    let s = all.find((x) => x.key === this.leadKey);
    if (!s) {
      s = [...all].sort((a, b) => b.seen - a.seen)[0];
      this.leadKey = s?.key ?? "";
    }
    return s ?? null;
  }

  /** Every other session gets a helper: live ones (waiting first), then ones that just finished. */
  helpers(now = Date.now()): HelperView[] {
    const lead = this.lead(now)?.key ?? "";
    for (const [k, f] of this.finished) if (now - f.ts > DONE_SHOW_MS) this.finished.delete(k);
    const live = this.sessions(now).filter((s) => s.key !== lead)
      .map((s): HelperView => ({ key: s.key, project: s.project, state: s.state, act: s.act, win: s.win ?? 0, host: s.host }));
    const done = [...this.finished].filter(([k]) => k !== lead && !this.live.has(k))
      .map(([k, f]): HelperView => ({ key: k, project: f.project, state: "done", act: "think", win: this.wins.get(k) ?? 0, host: this.hosts.get(k) }));
    return [...live, ...done];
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

/** Bring a session's terminal / editor to the front, or open it in the Claude app (`host`: the app's id
 *  for it; one window holds all its sessions). Says so if it can't. */
export function goToSession(ui: Overlay, win: number, host?: string) {
  if (host) {
    invoke<Went | null>("agent_focus", { win, project: "", agent: "claude", host })
      .then((w) => { if (!w?.opened) ui.say(wentTo(w, ""), { ms: 2800 }); })
      .catch(() => ui.say("Couldn't switch to it 😕", { ms: 2500 }));
    return;
  }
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
  // "Claude needs you" bubbles up now, and how long you've been at each one's window since
  const needs = new Map<string, number>();
  const unneed = (key: string) => { if (needs.delete(key)) c.ui.drop(`!claude:${key}`); };
  // the little helpers for the other sessions: redrawn on every event, and each second (a finished
  // one leaves after its cheer; they hide while he's in the air)
  const goHelper = (h: HelperView) => { alarm.ack(h.key); goToSession(c.ui, h.win, h.host); };
  const refresh = () => c.helpers?.update(w.helpers(), goHelper);
  setInterval(refresh, 1000);
  await listen<ClaudeEvent>("claude-event", ({ payload: e }) => {
    const key = e.session || e.project;
    const r = w.handle(e);
    if (e.event !== "notify" && !w.isWaiting(key)) {
      if (e.event !== "stop") alarm.clear(key);
      unneed(key); // answered in Claude Code itself
    }
    if (r) alarm.wait(key, e.ts, w.windowOf(key));
    const label = countLabel(w.counts());
    if (label !== last) { last = label; c.changed?.(); }
    refresh();
    c.onActivity?.();
    if (!r) return;
    if (r.kind === "needs" && c.asking?.().has(e.session)) return;
    const who = agentName(e.agent);
    // away from the desk: your phone too, if you linked one (notify.rs decides; Quiet mode is about
    // the desk). "Finished" goes from cc.rs itself, so a restart of this window can't lose it.
    if (r.kind === "needs" && who === "Claude") {
      const note = e.message && !/waiting for your input/i.test(e.message) ? e.message : "";
      invoke("tg_claude", { kind: r.kind, project: e.project ?? "", dur: 0, message: note }).catch(() => {});
    }
    if (r.kind === "done" && c.quiet()) return;
    const where = e.project ? ` in <b>${esc(e.project)}</b>` : "";
    const win = w.windowOf(key);
    const host = w.hostOf(key);
    const go = win || host ? [{ label: "Go to it", primary: true, fn: () => { alarm.ack(key); goToSession(c.ui, win, host); } }] : [];
    if (r.kind === "done") {
      // a long one (10 min or more) earns fireworks: he stays on the spot, so "Go to it" stays put too
      c.b.play((r.dur ?? 0) >= 10 * 60_000 ? "fireworks" : "celebrate", undefined, { force: true });
      c.ui.say(`✅ ${who} finished${where}<br><small>took ${fmtDur(r.dur ?? 0)}</small>`, { onClose: () => alarm.ack(key), html: true, ms: 12_000, key: `!claude:${key}`, prio: PRIO.low, buttons: go.length ? go : undefined });
    } else {
      needs.set(key, 0);
      c.b.play("holdSign", { text: `${who}!`, dur: 3.5 }, { force: true });
      const msg = e.message && !/waiting for your input/i.test(e.message) ? `<br><small>${esc(e.message.slice(0, 120))}</small>` : "";
      c.ui.say(`🔔 ${who} needs you${where}${msg}`, { onClose: () => alarm.ack(key), html: true, ms: 0, key: `!claude:${key}`, prio: PRIO.ask, buttons: go.length ? go : [{ label: "OK", primary: true, fn: () => alarm.ack(key) }] });
    }
  });
  // the waiting sound: checked every 2 s
  setInterval(() => {
    // Saying no in Claude Code tells us nothing. Busy in that session's own window for a few seconds:
    // you've seen what it asks.
    for (const [key, n] of needs) {
      const win = w.windowOf(key);
      if (!win || c.fg?.() !== win || (c.idleMs?.() ?? Infinity) > 2000 || !w.aloneIn(win, key)) continue;
      if (n >= 2) { alarm.ack(key); unneed(key); } else needs.set(key, n + 1);
    }
    const d = alarm.decide(Date.now(), c.fg?.() ?? 0, c.sound?.() ?? "off", !!c.hush?.());
    if (d.play === "chime") waitChime();
    if (d.play === "music") music.start(); else if (music.playing) music.stop();
  }, 2000);
  return w;
}
