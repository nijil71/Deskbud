// Cross-agent attention inbox: one live queue of Claude Code, Codex and Cursor sessions
// that need you. Built only from hook events Deskbud already stores (no network).

export type AgentId = "claude" | "codex" | "cursor";
export type Attention = "waiting" | "stuck" | "finished";

export interface AgentEvent {
  event: string;
  project?: string;
  session?: string;
  message?: string;
  ts: number;
  win?: number;
  act?: string;
  agent?: string;
  id?: string;
  tool?: string;
  /** pre / tool: which call it's about */
  call?: string;
  detail?: string;
  cut?: boolean;
  /** the session's name, and the Claude app's id for it (none: it runs in a terminal or an editor) */
  title?: string;
  host?: string;
}

export interface PermHint {
  id: string;
  agent?: string;
  session?: string;
  project?: string;
  tool?: string;
  detail?: string;
  preview?: string;
  cut?: boolean;
  ts: number;
}

export interface AttentionRow {
  key: string;
  agent: AgentId;
  project: string;
  session: string;
  state: Attention;
  /** when this attention state began (wait / stuck / finished clock) */
  since: number;
  seen: number;
  win: number;
  /** its name, "" if it has none */
  title: string;
  /** the Claude app's id for it, "" outside the app */
  host: string;
  context: string;
  permId?: string;
  permCut?: boolean;
  /** what's being asked, all of it; missing when only the events log mentions it (that has one line) */
  request?: PermRequest;
  /** you never answered its request here, so its terminal is still asking */
  asked?: boolean;
}

export interface PermRequest { tool: string; detail: string; preview: string }

/** The one rule for every Allow button: only next to the whole request. */
export function mayAllow(r: AttentionRow): boolean {
  return r.state === "waiting" && !!r.permId && !!r.request && !r.permCut;
}

interface Session {
  key: string;
  agent: AgentId;
  project: string;
  session: string;
  win: number;
  title: string;
  host: string;
  seen: number;
  /** working | waiting | finished | gone */
  phase: "working" | "waiting" | "finished";
  since: number;
  progressAt: number;
  /** commands and helpers it started that haven't come back yet */
  running: Set<string>;
  started: number;
  act: string;
  message: string;
  permId?: string;
  permCut?: boolean;
  permDetail?: string;
  request?: PermRequest;
  asked?: boolean;
}

/** No tool / prompt / stop for this long while a task is open → Stuck. */
export const STUCK_MS = 8 * 60_000;
/** …unless a command or a helper is still running: a long build or test run says nothing until it ends. */
export const RUNNING_MS = 30 * 60_000;
const LONG_ACTS = new Set(["run", "test", "build", "install", "git", "agent"]);
/** Finished rows stay until dismissed, or this long. */
export const FINISHED_KEEP_MS = 45 * 60_000;
/** No hook waits longer for Allow / Deny (PERM_PHONE_WAIT in cc.rs, and a little). One that was
 *  stopped halfway never says so. */
export const PERM_MAX_MS = 11 * 60_000;
/** Silent sessions drop off, matching the buddy's own stale window. */
export const STALE_MS = 3 * 3600_000;

const RANK: Record<Attention, number> = { waiting: 0, stuck: 1, finished: 2 };

export function agentId(a?: string): AgentId {
  return a === "codex" || a === "cursor" ? a : "claude";
}

/** Where "Go to it" took you (agentdesk.rs): the program that came to the front, and whether the session
 *  itself is open there. */
export interface Went { exe: string; opened: boolean }

/** What to say after "Go to it" (null: no window was found). The Claude app keeps all its sessions in one
 *  window: when he couldn't open the right one, its name is all that tells them apart. */
export function wentTo(went: Went | null, called: string): string {
  if (!went) return "I can't find its window. It may be closed.";
  const name = called ? `“${called}”` : "the session";
  return !went.opened && /^claude(\.exe)?$/i.test(went.exe) ? `Here's Claude. It's ${name} in its list.` : `Here it is: ${name}.`;
}

export function agentLabel(a: AgentId): string {
  return a === "codex" ? "Codex" : a === "cursor" ? "Cursor" : "Claude Code";
}

export function sessionKey(e: { agent?: string; session?: string; project?: string }): string {
  const agent = agentId(e.agent);
  const id = (e.session || e.project || "").trim();
  return `${agent}:${id || "session"}`;
}

/** Highest-priority inbox state and how many rows share it. Null when nothing needs you. */
export function pillSummary(rows: AttentionRow[]): { state: Attention; count: number; label: string } | null {
  if (!rows.length) return null;
  const state = rows[0].state;
  const count = rows.filter((r) => r.state === state).length;
  const word = state === "waiting" ? "waiting" : state === "stuck" ? "stuck" : "finished";
  return { state, count, label: `${count} ${word}` };
}

/** How long he shows that a session finished. Always there, nobody would see "1 waiting" come up. */
export const FINISHED_SHOW_MS = 60_000;

/** Which finished sessions his pill still shows: each for a minute that you're at the PC, or until you've
 *  looked at the list. (Waiting and stuck ones stay. The list and My day keep them all.) */
export class FinishedGlance {
  private shown = new Map<string, { since: number; ms: number }>();

  /** `ms` went by; `here`: with you at the PC. */
  tick(rows: AttentionRow[], ms: number, here: boolean) {
    const done = rows.filter((r) => r.state === "finished");
    for (const k of [...this.shown.keys()]) if (!done.some((r) => r.key === k)) this.shown.delete(k);
    for (const r of done) {
      const e = this.shown.get(r.key);
      const was = e?.since === r.since ? e.ms : 0; // (it finished again: that's new)
      this.shown.set(r.key, { since: r.since, ms: was + (here ? ms : 0) });
    }
  }

  /** You've seen these. */
  looked(rows: AttentionRow[]) {
    for (const r of rows) if (r.state === "finished") this.shown.set(r.key, { since: r.since, ms: Infinity });
  }

  /** The rows the pill counts. */
  pill(rows: AttentionRow[]) {
    return rows.filter((r) => {
      const e = this.shown.get(r.key);
      return r.state !== "finished" || !e || e.since !== r.since || e.ms < FINISHED_SHOW_MS;
    });
  }
}

/** Keep a floating box inside an area (rig px). */
export function clampBox(
  left: number, top: number, w: number, h: number,
  area: { x0: number; y0: number; x1: number; y1: number },
): { left: number; top: number } {
  const maxL = Math.max(area.x0, area.x1 - w);
  const maxT = Math.max(area.y0, area.y1 - h);
  return {
    left: Math.min(maxL, Math.max(area.x0, left)),
    top: Math.min(maxT, Math.max(area.y0, top)),
  };
}

/** Live wait clock: `2m 14s`, `9s`, `1h 04m`. */
export function fmtWait(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`;
  return `${Math.floor(s / 3600)}h ${String(Math.floor((s % 3600) / 60)).padStart(2, "0")}m`;
}

const ACT_LINE: Record<string, string> = {
  think: "Thinking", read: "Reading files", search: "Searching the code", edit: "Editing code",
  plan: "Planning", web: "Reading the web", agent: "Briefing a helper", test: "Running tests",
  build: "Building", install: "Installing packages", git: "Using git", run: "Running a command", tool: "Using a tool",
};

function clip(s: string, n: number) {
  const t = s.replace(/\s+/g, " ").trim();
  return t.length > n ? t.slice(0, n - 1) + "…" : t;
}

function contextOf(s: Session, state: Attention): string {
  if (state === "waiting") {
    if (s.permDetail) return clip(s.permDetail, 72);
    if (s.message && !/waiting for your input/i.test(s.message)) return clip(s.message, 72);
    return "Waiting for you";
  }
  if (state === "stuck") {
    const act = ACT_LINE[s.act] ?? "Working";
    return `${act} · no progress`;
  }
  if (s.message && s.message !== "completed" && s.message !== "ok") return clip(s.message, 72);
  if (s.started && s.seen > s.started) return `Finished · ${fmtWait(s.seen - s.started)}`;
  return "Finished · ready to check";
}

/** Pure inbox: feed hook events (and pending permission handles), then read sorted rows. */
export class AttentionInbox {
  private live = new Map<string, Session>();
  private dismissed = new Map<string, number>();
  stuckMs = STUCK_MS;

  handle(e: AgentEvent) {
    if (!e || typeof e.ts !== "number") return;
    const agent = agentId(e.agent);
    const key = sessionKey({ ...e, agent });
    if (e.event === "allow" || e.event === "deny") {
      const s = (e.id && [...this.live.values()].find((x) => x.permId === e.id)) || this.live.get(key);
      if (s?.permId && (!e.id || s.permId === e.id)) {
        s.permId = undefined;
        s.permCut = undefined;
        s.permDetail = undefined;
        if (s.phase === "waiting") { s.phase = "working"; s.since = e.ts; }
        s.asked = false;
        s.progressAt = e.ts;
        s.seen = e.ts;
      }
      return;
    }
    // nobody answered in time, or you're answering in the terminal
    if (e.event === "cancel") {
      if (e.id) this.dropPerm(e.id);
      return;
    }
    if (e.event === "perm") {
      this.touch(key, agent, e);
      const s = this.live.get(key)!;
      // the log's line about a request we already have in full
      if (s.request && s.permId && s.permId === e.id) return;
      s.request = undefined;
      s.phase = "waiting";
      s.since = e.ts;
      s.permId = e.id;
      // one of Claude's own questions needs one of its answers, not Allow: his bubble has those
      const asks = e.tool === "AskUserQuestion";
      s.permCut = !!e.cut || asks;
      s.permDetail = asks ? "Has a question for you" : e.detail || e.tool || "Permission request";
      this.undismiss(key, e.ts);
      return;
    }
    if (e.event === "end") {
      this.live.delete(key);
      this.dismissed.delete(key);
      return;
    }
    this.touch(key, agent, e);
    const s = this.live.get(key)!;
    if (e.win) s.win = e.win;
    if (e.project) s.project = e.project;
    if (e.title) s.title = e.title;
    if (e.host) s.host = e.host;
    s.seen = e.ts;
    if (e.act) s.act = e.act;
    if (e.message) s.message = e.message;
    if (e.event !== "notify") s.asked = false; // it moved on, so it was answered

    if (e.event === "prompt") {
      s.phase = "working";
      s.since = e.ts;
      s.progressAt = e.ts;
      s.started = e.ts;
      s.act = "think";
      s.permId = undefined;
      s.running.clear();
      this.undismiss(key, e.ts);
      return;
    }
    if (e.event === "pre" || e.event === "tool") {
      if (s.phase === "waiting" && e.ts >= s.since) {
        s.phase = "working";
        s.since = e.ts;
        s.permId = undefined;
      } else if (s.phase === "finished") {
        s.phase = "working";
        s.since = e.ts;
        s.started = s.started || e.ts;
      }
      s.progressAt = e.ts;
      if (e.event === "pre" && e.act) s.act = e.act;
      const call = e.call ?? "";
      if (e.event === "tool") { s.act = "think"; s.running.delete(call); }
      else if (LONG_ACTS.has(e.act ?? "")) s.running.add(call);
      this.undismiss(key, e.ts);
      return;
    }
    if (e.event === "notify") {
      const idle = /waiting for your input/i.test(e.message ?? "");
      if (idle && s.phase === "finished" && e.ts - s.since < 5 * 60_000) return;
      s.phase = "waiting";
      s.since = e.ts;
      this.undismiss(key, e.ts);
      return;
    }
    if (e.event === "stop") {
      s.phase = "finished";
      s.since = e.ts;
      s.running.clear();
      s.progressAt = e.ts;
      s.permId = undefined;
      this.undismiss(key, e.ts);
    }
  }

  /** Pending permission from the buddy inbox (has an Allow / Deny handle). */
  applyPerm(p: PermHint) {
    this.handle({
      event: "perm",
      agent: p.agent,
      session: p.session,
      project: p.project,
      ts: p.ts,
      id: p.id,
      tool: p.tool,
      detail: p.detail || p.tool,
      cut: p.cut,
    });
    const s = this.live.get(sessionKey(p));
    if (s?.permId === p.id && p.tool !== "AskUserQuestion")
      s.request = { tool: p.tool || "a tool", detail: p.detail ?? "", preview: p.preview ?? "" };
  }

  dropPerm(id: string) {
    for (const s of this.live.values()) {
      if (s.permId === id) {
        s.permId = undefined;
        s.permCut = undefined;
        s.permDetail = undefined;
        // timed out or taken back: the terminal asks, so this is no longer waiting on the inbox
        if (s.phase === "waiting") {
          s.asked = true;
          s.phase = "working";
          s.since = s.seen;
          s.progressAt = s.seen;
        }
      }
    }
  }

  dismiss(key: string, at = Date.now()) {
    this.dismissed.set(key, at);
  }

  isDismissed(key: string, at: number) {
    return (this.dismissed.get(key) ?? 0) >= at;
  }

  rows(now = Date.now()): AttentionRow[] {
    this.gc(now);
    const out: AttentionRow[] = [];
    for (const s of this.live.values()) {
      const state = this.stateOf(s, now);
      if (!state) continue;
      const gone = this.dismissed.get(s.key);
      if (gone !== undefined && gone >= s.since) continue;
      out.push({
        key: s.key,
        agent: s.agent,
        project: s.project,
        session: s.session,
        state,
        since: state === "stuck" ? s.progressAt : s.since,
        seen: s.seen,
        win: s.win,
        title: s.title,
        host: s.host,
        context: contextOf(s, state),
        permId: state === "waiting" ? s.permId : undefined,
        permCut: state === "waiting" ? s.permCut : undefined,
        request: state === "waiting" && s.permId ? s.request : undefined,
        asked: state === "stuck" && s.asked ? true : undefined,
      });
    }
    return out.sort((a, b) => {
      const d = RANK[a.state] - RANK[b.state];
      return d !== 0 ? d : a.since - b.since;
    });
  }

  private stateOf(s: Session, now: number): Attention | null {
    if (s.phase === "waiting") return "waiting";
    if (s.phase === "finished") return now - s.since <= FINISHED_KEEP_MS ? "finished" : null;
    // (one whose request nobody answered isn't running anything: it asks in its terminal)
    const quiet = s.running.size && !s.asked ? Math.max(RUNNING_MS, this.stuckMs) : this.stuckMs;
    if (s.phase === "working" && now - s.progressAt >= quiet) return "stuck";
    return null;
  }

  private touch(key: string, agent: AgentId, e: AgentEvent) {
    let s = this.live.get(key);
    if (!s) {
      s = {
        key, agent, project: e.project ?? "", session: e.session ?? "", win: e.win ?? 0,
        title: e.title ?? "", host: e.host ?? "",
        seen: e.ts, phase: "working", since: e.ts, progressAt: e.ts, running: new Set(), started: 0, act: "think", message: "",
      };
      this.live.set(key, s);
    }
  }

  private undismiss(key: string, ts: number) {
    const d = this.dismissed.get(key);
    if (d !== undefined && ts > d) this.dismissed.delete(key);
  }

  private gc(now: number) {
    for (const [k, s] of this.live) {
      if (now - s.seen > STALE_MS) this.live.delete(k);
      else if (s.permId && now - s.since > PERM_MAX_MS) this.dropPerm(s.permId);
    }
    for (const [k, t] of this.dismissed) {
      if (now - t > STALE_MS) this.dismissed.delete(k);
    }
  }
}

/** Replay a log into a fresh inbox (panel load, tests). Later events win. */
export function inboxFrom(events: AgentEvent[], perms: PermHint[] = [], stuckMs = STUCK_MS): AttentionInbox {
  const box = new AttentionInbox();
  box.stuckMs = stuckMs;
  const seen = new Set<string>();
  for (const e of events) {
    const id = `${e.ts}|${e.event}|${e.agent ?? ""}|${e.session ?? ""}|${e.project ?? ""}|${e.id ?? ""}`;
    if (seen.has(id)) continue;
    seen.add(id);
    box.handle(e);
  }
  const closed = new Set(
    events.filter((e) => (e.event === "allow" || e.event === "deny" || e.event === "cancel") && e.id).map((e) => e.id!),
  );
  for (const p of perms) if (!closed.has(p.id)) box.applyPerm(p);
  return box;
}
